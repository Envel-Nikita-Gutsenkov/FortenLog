import { api } from '../api.js';
import { store } from '../store.js';
import { escapeHtml, escapeAttr } from '../utils.js';
import { buildWidgetDOM, destroyAllWidgetCharts } from './dashboard/WidgetDOM.js';
import {
    configureWidgetModal,
    openPresetPicker,
    openModal,
    closeModal
} from './dashboard/WidgetModal.js';
import {
    WIDGET_PRESETS,
    DASHBOARD_TEMPLATES,
    createWidgetFromPreset,
    createTemplateWidgets,
    normalizeWidget,
    validateWidgetJSON,
    computeDateRange,
    previewClass
} from './dashboard/presets.js';

if (!window.activeDashboardCharts) {
    window.activeDashboardCharts = {};
}

const DEFAULT_STATUS_TIMEOUT = 4500;

export async function renderDashboardBuilder() {
    const container = document.getElementById('view-content');
    if (!container) return;

    container.innerHTML = `
        <div class="view-header builder-header">
            <div>
                <h1 class="view-title">Custom Dashboard Builder</h1>
                <p class="view-subtitle">Compose visual telemetry reports from templates, presets or custom queries.</p>
            </div>
        </div>

        <div class="builder-toolbar card">
            <div class="builder-toolbar-row">
                <div class="builder-control">
                    <label class="highlight-label" for="builder-project">Project</label>
                    <select id="builder-project" class="search-input builder-select"></select>
                </div>
                <div class="builder-control builder-control-grow">
                    <label class="highlight-label" for="builder-dashboard">Dashboard</label>
                    <select id="builder-dashboard" class="search-input builder-select"></select>
                </div>
                <div class="builder-control">
                    <label class="highlight-label" for="builder-range">Time range</label>
                    <select id="builder-range" class="search-input builder-select">
                        <option value="7d">Last 7 days</option>
                        <option value="30d" selected>Last 30 days</option>
                        <option value="90d">Last 90 days</option>
                        <option value="all">All time</option>
                    </select>
                </div>
                <div class="builder-control">
                    <label class="highlight-label" for="builder-granularity">Granularity</label>
                    <select id="builder-granularity" class="search-input builder-select">
                        <option value="day" selected>Daily</option>
                        <option value="week">Weekly</option>
                        <option value="month">Monthly</option>
                    </select>
                </div>
            </div>
            <div class="builder-toolbar-row builder-actions-row">
                <button type="button" class="btn" id="builder-new-template">Templates</button>
                <button type="button" class="btn" id="builder-refresh">↻ Refresh</button>
                <div class="builder-actions-spacer"></div>
                <button type="button" class="btn" id="builder-export-json">Export JSON</button>
                <button type="button" class="btn" id="builder-import-json">Import JSON</button>
                <button type="button" class="btn btn-danger" id="builder-delete-dashboard" disabled>Delete</button>
                <button type="button" class="btn" id="builder-save-dashboard">Save Dashboard</button>
                <button type="button" class="btn btn-primary" id="builder-add-widget">+ Add Widget</button>
            </div>
            <div class="builder-status" id="builder-status" role="status" aria-live="polite"></div>
        </div>

        <div id="builder-grid" class="builder-grid"></div>
    `;

    const grid = container.querySelector('#builder-grid');
    const selectProject = container.querySelector('#builder-project');
    const selectDashboard = container.querySelector('#builder-dashboard');
    const rangeSelect = container.querySelector('#builder-range');
    const granularitySelect = container.querySelector('#builder-granularity');
    const statusEl = container.querySelector('#builder-status');
    const btnDelete = container.querySelector('#builder-delete-dashboard');


    let widgets = [];
    let projectsList = [];
    let dashboardsList = [];
    let currentProjectId = '';
    let currentDashboardId = null;
    let currentDashboardName = '';
    let rangeKey = '30d';
    let granularity = 'day';
    let statusTimer = null;
    let renderToken = 0;

    const setStatus = (message, type = '') => {
        if (!statusEl) return;
        statusEl.textContent = message || '';
        statusEl.className = `builder-status${type ? ` builder-status-${type}` : ''}`;
        if (statusTimer) clearTimeout(statusTimer);
        if (message) {
            statusTimer = setTimeout(() => {
                if (statusEl) {
                    statusEl.textContent = '';
                    statusEl.className = 'builder-status';
                }
            }, DEFAULT_STATUS_TIMEOUT);
        }
    };

    const draftKey = (projectId) => `fortenlog_dashboard_draft_${projectId || 'default'}`;

    const loadDraft = (projectId) => {
        try {
            const raw = localStorage.getItem(draftKey(projectId));
            if (!raw) return null;
            const parsed = JSON.parse(raw);
            if (!parsed || !Array.isArray(parsed.widgets)) return null;
            return parsed;
        } catch (_) {
            return null;
        }
    };

    const saveState = () => {
        if (!currentProjectId) return;
        try {
            localStorage.setItem(draftKey(currentProjectId), JSON.stringify({
                dashboardId: currentDashboardId,
                name: currentDashboardName,
                widgets
            }));
        } catch (_) {}
    };

    const clearDraft = (projectId) => {
        try { localStorage.removeItem(draftKey(projectId)); } catch (_) {}
    };

    const updateToolbar = () => {
        if (btnDelete) btnDelete.disabled = !currentDashboardId;
    };

    const getRange = () => {
        const dates = computeDateRange(rangeKey);
        const range = { granularity };
        if (dates.from) {
            range.from = dates.from;
            range.to = dates.to;
        }
        return range;
    };

    const previewMarkup = (preview) => `
        <div class="preset-preview ${previewClass(preview)}" aria-hidden="true">
            <span class="pp-line pp-1"></span><span class="pp-line pp-2"></span><span class="pp-line pp-3"></span>
            <span class="pp-dot pp-4"></span>
        </div>
    `;

    const serializeWidgets = () => widgets.map(w => {
        const copy = JSON.parse(JSON.stringify(w));
        delete copy._domId;
        return copy;
    });

    // -----------------------------------------------------------------------
    // Widget state operations
    // -----------------------------------------------------------------------

    const swapWidgets = async (indexA, indexB) => {
        if (indexA < 0 || indexA >= widgets.length || indexB < 0 || indexB >= widgets.length) return;
        const tmp = widgets[indexA];
        widgets[indexA] = widgets[indexB];
        widgets[indexB] = tmp;
        await renderAllWidgets();
    };

    const deleteWidget = async (index) => {
        if (index < 0 || index >= widgets.length) return;
        widgets.splice(index, 1);
        await renderAllWidgets();
    };

    const duplicateWidget = async (index) => {
        if (index < 0 || index >= widgets.length) return;
        const copy = JSON.parse(JSON.stringify(widgets[index]));
        copy.title = `${(copy.title || 'Widget').replace(/ \(copy\)$/, '')} (copy)`;
        widgets.splice(index + 1, 0, copy);
        await renderAllWidgets();
        setStatus('Widget duplicated', 'success');
    };

    const editWidget = async (index) => {
        if (index < 0 || index >= widgets.length) return;
        await configureWidgetModal({
            widgetData: widgets[index],
            editingIndex: index,
            projectsList,
            defaultProjectId: currentProjectId,
            widgets,
            renderAllWidgets
        });
    };

    const applyTemplate = async (templateId, replaceExisting = false) => {
        const template = DASHBOARD_TEMPLATES.find(t => t.id === templateId);
        if (!template) return;
        if (replaceExisting && widgets.length > 0) {
            const ok = window.confirm(`Replace the current ${widgets.length} widget(s) with the "${template.name}" template?`);
            if (!ok) return;
        }
        const created = createTemplateWidgets(templateId, currentProjectId);
        if (created.length === 0) {
            setStatus('Template has no widgets', 'error');
            return;
        }
        widgets = created;
        currentDashboardId = null;
        currentDashboardName = template.name;
        if (selectDashboard) selectDashboard.value = '';
        closeModal();
        await renderAllWidgets();
        setStatus(`Applied template "${template.name}" — save the dashboard to keep it`, 'success');
    };

    const quickAddPreset = async (presetId) => {
        const widget = createWidgetFromPreset(presetId, currentProjectId);
        if (!widget) return;
        widgets.push(widget);
        await renderAllWidgets();
        setStatus('Widget added', 'success');
    };

    // -----------------------------------------------------------------------
    // Empty state and template picker
    // -----------------------------------------------------------------------

    const renderEmptyState = () => {
        const templatesHtml = DASHBOARD_TEMPLATES.map(tpl => `
            <div class="template-card" data-template="${escapeAttr(tpl.id)}" style="--preset-accent:${escapeAttr(tpl.accent || '#6c5ce7')}">
                ${previewMarkup(tpl.preview)}
                <div class="template-card-body">
                    <div class="template-title">${escapeHtml(tpl.name)}</div>
                    <div class="template-desc">${escapeHtml(tpl.description)}</div>
                    <div class="template-meta">${tpl.presets.length} widgets</div>
                </div>
                <button type="button" class="btn btn-primary btn-sm template-use" data-template="${escapeAttr(tpl.id)}">Use template</button>
            </div>
        `).join('');

        const quickPresetsHtml = WIDGET_PRESETS.map(preset => `
            <button type="button" class="quick-preset" data-preset="${escapeAttr(preset.id)}" style="--preset-accent:${escapeAttr(preset.accent || '#6c5ce7')}">
                ${previewMarkup(preset.preview)}
                <span class="quick-preset-title">${escapeHtml(preset.title)}</span>
                <span class="quick-preset-badge">${escapeHtml(preset.badge || 'Widget')}</span>
            </button>
        `).join('');

        grid.innerHTML = `
            <div class="builder-empty">
                <div class="builder-empty-head">
                    <h2>Start with a ready-made dashboard</h2>
                    <p>Pick a template to get KPIs, trends, breakdowns and reliability panels in one click. Everything can be edited afterwards.</p>
                </div>
                <div class="builder-templates">${templatesHtml}</div>
                <div class="builder-start-row">
                    <button type="button" class="btn" id="builder-empty-add">+ Start with a single widget</button>
                    <button type="button" class="btn btn-ghost" id="builder-empty-save">Save empty dashboard</button>
                </div>
                <div class="builder-section-head">
                    <h3>Quick widgets</h3>
                    <span class="builder-section-hint">Click any widget to add it instantly</span>
                </div>
                <div class="builder-quick-presets">${quickPresetsHtml}</div>
            </div>
        `;

        grid.querySelectorAll('.template-use, .template-card').forEach(el => {
            const id = el.dataset.template;
            if (!id) return;
            el.onclick = (e) => {
                if (el.classList.contains('template-card') && e.target.closest('.template-use')) return;
                applyTemplate(id, false);
            };
        });
        grid.querySelectorAll('.quick-preset').forEach(btn => {
            btn.onclick = () => quickAddPreset(btn.dataset.preset);
        });
        const addBtn = grid.querySelector('#builder-empty-add');
        if (addBtn) addBtn.onclick = () => addWidget();
        const saveBtn = grid.querySelector('#builder-empty-save');
        if (saveBtn) saveBtn.onclick = () => openSaveDialog();
    };

    const openTemplatePicker = () => {
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>Dashboard Templates</h2>
                        <p class="wm-subtitle">Start from a curated set of widgets. You can customize everything later.</p>
                    </div>
                    <button class="wm-close" id="tpl-close" type="button" aria-label="Close">✕</button>
                </div>
                <div class="wm-body">
                    <div class="builder-templates builder-templates-modal">
                        ${DASHBOARD_TEMPLATES.map(tpl => `
                            <div class="template-card" data-template="${escapeAttr(tpl.id)}" style="--preset-accent:${escapeAttr(tpl.accent || '#6c5ce7')}">
                                ${previewMarkup(tpl.preview)}
                                <div class="template-card-body">
                                    <div class="template-title">${escapeHtml(tpl.name)}</div>
                                    <div class="template-desc">${escapeHtml(tpl.description)}</div>
                                    <div class="template-meta">${tpl.presets.length} widgets</div>
                                </div>
                                <button type="button" class="btn btn-primary btn-sm template-use" data-template="${escapeAttr(tpl.id)}">Use template</button>
                            </div>
                        `).join('')}
                    </div>
                </div>
            </div>
        `, true);
        if (!content) return;
        content.querySelector('#tpl-close').onclick = closeModal;
        content.querySelectorAll('.template-use').forEach(btn => {
            btn.onclick = () => applyTemplate(btn.dataset.template, true);
        });
    };

    // -----------------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------------

    const openSaveDialog = () => {
        const suggested = currentDashboardName || 'My Analytics Dashboard';
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${currentDashboardId ? 'Save Dashboard' : 'New Dashboard'}</h2>
                        <p class="wm-subtitle">${widgets.length} widget(s) · project: ${escapeHtml(currentProjectId || '—')}</p>
                    </div>
                    <button class="wm-close" id="sd-close" type="button" aria-label="Close">✕</button>
                </div>
                <div class="wm-body">
                    <div class="wm-field">
                        <label class="wm-label" for="sd-name">Dashboard name</label>
                        <input class="search-input" id="sd-name" type="text" maxlength="120" value="${escapeAttr(suggested)}" placeholder="My Analytics Dashboard">
                    </div>
                    <div class="wm-error" id="sd-error" role="alert" style="display:none;"></div>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="sd-cancel" type="button">Cancel</button>
                    <button class="btn btn-primary" id="sd-save" type="button">Save Dashboard</button>
                </div>
            </div>
        `);
        if (!content) return;
        const nameInput = content.querySelector('#sd-name');
        const errorEl = content.querySelector('#sd-error');
        const showError = (msg) => {
            errorEl.textContent = msg || '';
            errorEl.style.display = msg ? '' : 'none';
        };
        content.querySelector('#sd-close').onclick = closeModal;
        content.querySelector('#sd-cancel').onclick = closeModal;
        const saveBtn = content.querySelector('#sd-save');
        saveBtn.onclick = async () => {
            const name = (nameInput.value || '').trim();
            if (!name) { showError('Please enter a dashboard name.'); return; }
            if (!currentProjectId) { showError('Please choose a project first.'); return; }
            saveBtn.disabled = true;
            const res = await api('/api/dashboards', {
                method: 'POST',
                body: JSON.stringify({
                    id: currentDashboardId || undefined,
                    name,
                    project_id: currentProjectId,
                    config: serializeWidgets()
                })
            });
            saveBtn.disabled = false;
            if (res.status !== 200 && res.status !== 201) {
                showError(`Failed to save dashboard${res.error ? `: ${res.error}` : ''}`);
                return;
            }
            if (res.data && res.data.id) currentDashboardId = res.data.id;
            currentDashboardName = name;
            saveState();
            closeModal();
            await refreshDashboards({ preserveDraft: true });
            updateToolbar();
            setStatus('Dashboard saved', 'success');
        };
        nameInput.onkeydown = (e) => {
            if (e.key === 'Enter') saveBtn.click();
        };
        nameInput.focus();
        nameInput.select();
    };

    const openJsonEditor = ({ title, subtitle, initial, applyLabel, onApply }) => {
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${escapeHtml(title)}</h2>
                        <p class="wm-subtitle">${escapeHtml(subtitle || '')}</p>
                    </div>
                    <button class="wm-close" id="je-close" type="button" aria-label="Close">✕</button>
                </div>
                <div class="wm-body">
                    <div class="wm-field">
                        <label class="wm-label" for="je-textarea">JSON</label>
                        <textarea class="search-input wm-json-textarea" id="je-textarea" spellcheck="false" placeholder="Paste widget or dashboard JSON here…">${escapeHtml(initial || '')}</textarea>
                    </div>
                    <div class="wm-error" id="je-error" role="alert" style="display:none;"></div>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="je-cancel" type="button">Close</button>
                    <button class="btn btn-primary" id="je-apply" type="button">${escapeHtml(applyLabel || 'Apply')}</button>
                </div>
            </div>
        `, true);
        if (!content) return;
        const textarea = content.querySelector('#je-textarea');
        const errorEl = content.querySelector('#je-error');
        const showError = (msg) => {
            errorEl.textContent = msg || '';
            errorEl.style.display = msg ? '' : 'none';
        };
        content.querySelector('#je-close').onclick = closeModal;
        content.querySelector('#je-cancel').onclick = closeModal;
        const applyBtn = content.querySelector('#je-apply');
        applyBtn.onclick = async () => {
            showError('');
            let parsed;
            try {
                parsed = JSON.parse(textarea.value);
            } catch (e) {
                showError(`Invalid JSON: ${e.message}`);
                return;
            }
            const message = onApply(parsed);
            if (message) {
                showError(message);
                return;
            }
            closeModal();
        };
    };

    const exportJson = () => {
        const payload = {
            name: currentDashboardName || 'Dashboard',
            widgets: serializeWidgets()
        };
        const initial = JSON.stringify(payload, null, 2);
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>Export Dashboard JSON</h2>
                        <p class="wm-subtitle">Copy this JSON to back up or share the dashboard.</p>
                    </div>
                    <button class="wm-close" id="ex-close" type="button" aria-label="Close">✕</button>
                </div>
                <div class="wm-body">
                    <textarea class="search-input wm-json-textarea" id="ex-textarea" readonly spellcheck="false">${escapeHtml(initial)}</textarea>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="ex-close-btn" type="button">Close</button>
                    <button class="btn btn-primary" id="ex-copy" type="button">Copy to clipboard</button>
                </div>
            </div>
        `, true);
        if (!content) return;
        content.querySelector('#ex-close').onclick = closeModal;
        content.querySelector('#ex-close-btn').onclick = closeModal;
        content.querySelector('#ex-copy').onclick = async () => {
            const textarea = content.querySelector('#ex-textarea');
            try {
                await navigator.clipboard.writeText(textarea.value);
                setStatus('Dashboard JSON copied', 'success');
            } catch (_) {
                textarea.select();
                try { document.execCommand('copy'); setStatus('Dashboard JSON copied', 'success'); }
                catch (__) { setStatus('Select and copy the JSON manually', 'error'); }
            }
        };
    };

    const importJson = () => {
        openJsonEditor({
            title: 'Import JSON',
            subtitle: 'Paste a single widget, an array of widgets, or { name, widgets }.',
            initial: '',
            applyLabel: 'Import',
            onApply: (parsed) => {
                let list = [];
                let importedName = '';
                if (Array.isArray(parsed)) {
                    list = parsed;
                } else if (parsed && typeof parsed === 'object' && Array.isArray(parsed.widgets)) {
                    list = parsed.widgets;
                    importedName = typeof parsed.name === 'string' ? parsed.name.trim() : '';
                } else {
                    list = [parsed];
                }
                const normalized = [];
                for (let i = 0; i < list.length; i++) {
                    try {
                        normalized.push(validateWidgetJSON(list[i], currentProjectId));
                    } catch (e) {
                        return `Item ${i + 1}: ${e.message}`;
                    }
                }
                if (normalized.length === 0) return 'No widgets found in JSON.';
                if (importedName || (parsed && typeof parsed === 'object' && Array.isArray(parsed.widgets))) {
                    widgets = normalized;
                    currentDashboardId = null;
                    currentDashboardName = importedName || currentDashboardName || '';
                    if (selectDashboard) selectDashboard.value = '';
                } else {
                    widgets.push(...normalized);
                }
                renderAllWidgets();
                setStatus(`Imported ${normalized.length} widget(s)`, 'success');
                return '';
            }
        });
    };

    const editJsonWidget = (index) => {
        if (index < 0 || index >= widgets.length) return;
        openJsonEditor({
            title: 'Widget JSON',
            subtitle: 'Edit the widget configuration directly. Changes are validated before applying.',
            initial: JSON.stringify(widgets[index], null, 2),
            applyLabel: 'Apply Widget',
            onApply: (parsed) => {
                let normalized;
                try {
                    normalized = validateWidgetJSON(parsed, currentProjectId);
                } catch (e) {
                    return e.message;
                }
                widgets[index] = normalized;
                renderAllWidgets();
                setStatus('Widget updated from JSON', 'success');
                return '';
            }
        });
    };

    // -----------------------------------------------------------------------
    // Render and data loading
    // -----------------------------------------------------------------------

    const renderAllWidgets = async () => {
        if (!grid) return;
        saveState();
        updateToolbar();
        destroyAllWidgetCharts();
        grid.innerHTML = '';
        renderToken++;
        const token = renderToken;

        if (widgets.length === 0) {
            renderEmptyState();
            return;
        }

        const callbacks = {
            widgets,
            editWidget,
            editJsonWidget,
            duplicateWidget,
            deleteWidget,
            swapWidgets,
            saveState,
            renderAllWidgets,
            getRange
        };

        await Promise.all(widgets.map((w, idx) => buildWidgetDOM({ w, idx, grid, callbacks })));
        if (token !== renderToken) return;
    };

    const normalizeDashboardConfig = (config) => {
        let raw = config;
        if (typeof raw === 'string') {
            try { raw = JSON.parse(raw); } catch (_) { raw = []; }
        }
        if (!Array.isArray(raw)) return [];
        return raw.map(item => normalizeWidget(item, currentProjectId)).filter(Boolean);
    };

    const applyDashboard = (dash) => {
        if (!dash) return;
        currentDashboardId = dash.id;
        currentDashboardName = dash.name || '';
        widgets = normalizeDashboardConfig(dash.config);
        if (selectDashboard) selectDashboard.value = dash.id;
    };

    const refreshDashboards = async (opts = {}) => {
        if (!currentProjectId) return;
        const res = await api(`/api/dashboards?project_id=${encodeURIComponent(currentProjectId)}`);
        if (res.status !== 200) {
            setStatus(`Failed to load dashboards${res.error ? `: ${res.error}` : ''}`, 'error');
            return;
        }
        dashboardsList = Array.isArray(res.data) ? res.data : [];
        if (selectDashboard) {
            selectDashboard.innerHTML = '<option value="">New blank dashboard</option>' + dashboardsList.map(d => {
                const selected = d.id === currentDashboardId ? ' selected' : '';
                return `<option value="${escapeAttr(d.id)}"${selected}>${escapeHtml(d.name || 'Untitled Dashboard')}</option>`;
            }).join('');
        }

        if (!opts.preserveDraft) {
            const draft = opts.newBlank ? null : loadDraft(currentProjectId);
            if (draft && draft.widgets.length > 0) {
                widgets = draft.widgets.map(w => normalizeWidget(w, currentProjectId)).filter(Boolean);
                currentDashboardName = typeof draft.name === 'string' ? draft.name : '';
                currentDashboardId = draft.dashboardId && dashboardsList.some(d => d.id === draft.dashboardId)
                    ? draft.dashboardId
                    : null;
                if (selectDashboard) selectDashboard.value = currentDashboardId || '';
                return;
            }
            if (dashboardsList.length > 0 && !opts.newBlank) {
                applyDashboard(dashboardsList[0]);
                return;
            }
            widgets = [];
            currentDashboardId = null;
            currentDashboardName = '';
            if (selectDashboard) selectDashboard.value = '';
        } else if (currentDashboardId && selectDashboard) {
            selectDashboard.value = currentDashboardId;
        }
    };

    const loadProject = async (projectId) => {
        currentProjectId = projectId || '';
        currentDashboardId = null;
        currentDashboardName = '';
        widgets = [];
        dashboardsList = [];
        if (selectProject) selectProject.value = projectId || '';
        if (!currentProjectId) {
            grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>No project selected</h2><p>Choose a project in the toolbar to start building dashboards.</p></div></div>`;
            return;
        }
        grid.innerHTML = `<div class="builder-loading"><span class="spinner"></span><span>Loading dashboards…</span></div>`;
        await refreshDashboards();
        await renderAllWidgets();
    };

    // -----------------------------------------------------------------------
    // Widget add flow
    // -----------------------------------------------------------------------

    const addWidget = () => {
        if (!currentProjectId) {
            setStatus('Choose a project first', 'error');
            return;
        }
        openPresetPicker({
            projectId: currentProjectId,
            onUsePreset: async (presetId) => {
                const widget = createWidgetFromPreset(presetId, currentProjectId);
                if (!widget) return;
                widgets.push(widget);
                closeModal();
                await renderAllWidgets();
                setStatus('Widget added', 'success');
            },
            onEditPreset: async (presetId) => {
                const widget = createWidgetFromPreset(presetId, currentProjectId);
                if (!widget) return;
                await configureWidgetModal({
                    widgetData: widget,
                    editingIndex: null,
                    projectsList,
                    defaultProjectId: currentProjectId,
                    widgets,
                    renderAllWidgets
                });
            },
            onBlank: async () => {
                await configureWidgetModal({
                    widgetData: null,
                    editingIndex: null,
                    projectsList,
                    defaultProjectId: currentProjectId,
                    widgets,
                    renderAllWidgets
                });
            }
        });
    };

    // -----------------------------------------------------------------------
    // Toolbar bindings
    // -----------------------------------------------------------------------

    selectProject.onchange = async () => {
        await loadProject(selectProject.value);
    };

    selectDashboard.onchange = async () => {
        const id = selectDashboard.value;
        if (!id) {
            currentDashboardId = null;
            currentDashboardName = '';
            widgets = [];
            await renderAllWidgets();
            return;
        }
        const dash = dashboardsList.find(d => d.id === id);
        if (!dash) return;
        applyDashboard(dash);
        await renderAllWidgets();
    };

    rangeSelect.onchange = async () => {
        rangeKey = rangeSelect.value;
        await renderAllWidgets();
        setStatus('Time range updated');
    };

    granularitySelect.onchange = async () => {
        granularity = granularitySelect.value;
        await renderAllWidgets();
        setStatus('Granularity updated');
    };

    container.querySelector('#builder-refresh').onclick = async () => {
        await renderAllWidgets();
        setStatus('Data refreshed');
    };
    container.querySelector('#builder-new-template').onclick = () => openTemplatePicker();
    container.querySelector('#builder-add-widget').onclick = () => addWidget();
    container.querySelector('#builder-save-dashboard').onclick = () => {
        if (!currentProjectId) {
            setStatus('Choose a project first', 'error');
            return;
        }
        openSaveDialog();
    };
    container.querySelector('#builder-export-json').onclick = () => exportJson();
    container.querySelector('#builder-import-json').onclick = () => importJson();

    btnDelete.onclick = async () => {
        if (!currentDashboardId) return;
        const ok = window.confirm(`Delete dashboard "${currentDashboardName || 'Untitled Dashboard'}"? This cannot be undone.`);
        if (!ok) return;
        const res = await api(`/api/dashboards/${encodeURIComponent(currentDashboardId)}`, { method: 'DELETE' });
        if (res.status !== 200 && res.status !== 204) {
            setStatus(`Failed to delete dashboard${res.error ? `: ${res.error}` : ''}`, 'error');
            return;
        }
        clearDraft(currentProjectId);
        currentDashboardId = null;
        currentDashboardName = '';
        widgets = [];
        await refreshDashboards({ newBlank: true });
        await renderAllWidgets();
        setStatus('Dashboard deleted', 'success');
    };


    // -----------------------------------------------------------------------
    // Initialization
    // -----------------------------------------------------------------------

    const projectsRes = await api('/api/settings/projects');
    if (projectsRes.status !== 200) {
        grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>Unable to load projects</h2><p>${escapeHtml(projectsRes.error || 'Request failed')}</p></div></div>`;
        return;
    }
    projectsList = Array.isArray(projectsRes.data) ? projectsRes.data : [];
    if (selectProject) {
        selectProject.innerHTML = projectsList.length > 0
            ? projectsList.map(p => `<option value="${escapeAttr(p.id)}">${escapeHtml(p.name || p.id)}</option>`).join('')
            : '<option value="">No projects available</option>';
    }
    if (projectsList.length === 0) {
        grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>No projects yet</h2><p>Create a project first, then come back to build dashboards.</p></div></div>`;
        return;
    }
    const preferred = store.currentProjectId && projectsList.some(p => p.id === store.currentProjectId)
        ? store.currentProjectId
        : projectsList[0].id;
    await loadProject(preferred);
}
