import { api } from '../api.js';
import { store } from '../store.js';
import { escapeHtml, escapeAttr } from '../utils.js';
import { buildWidgetDOM, destroyAllWidgetCharts } from './dashboard/WidgetDOM.js';
import { setFormatLang } from './dashboard/formatters.js';
import {
    configureWidgetModal,
    openPresetPicker,
    openModal,
    closeModal
} from './dashboard/WidgetModal.js';
import {
    WIDGET_PRESETS,
    DASHBOARD_TEMPLATES,
    CATALOG_ENGINE,
    createWidgetFromPreset,
    createWidgetFromCatalogMetric,
    createTemplateWidgets,
    normalizeWidget,
    validateWidgetJSON,
    computeDateRange,
    previewClass
} from './dashboard/presets.js';
import {
    t,
    initLang,
    setLang,
    getLang,
    syncDocumentLang,
    localizePreset,
    localizeTemplate
} from './dashboard/i18n.js';

if (!window.activeDashboardCharts) {
    window.activeDashboardCharts = {};
}

const DEFAULT_STATUS_TIMEOUT = 4500;

export async function renderDashboardBuilder(preferredProjectId = '') {
    const container = document.getElementById('view-content');
    if (!container) return;
    const preferred = typeof preferredProjectId === 'string' ? preferredProjectId : '';
    try {
        await renderBuilderView(container, preferred);
    } catch (err) {
        console.error('Failed to render dashboard builder', err);
        container.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>${escapeHtml(t('builder.projectsLoadFailedTitle'))}</h2><p>${escapeHtml((err && err.message) || t('builder.requestFailed'))}</p></div></div>`;
    }
}

async function renderBuilderView(container, preferredProjectId = '') {
    initLang();
    syncDocumentLang();
    setFormatLang(getLang());

    container.innerHTML = `
        <div class="view-header builder-header">
            <div>
                <h1 class="view-title">${t('builder.title')}</h1>
                <p class="view-subtitle">${t('builder.subtitle')}</p>
            </div>
        </div>

        <div class="builder-toolbar card">
            <div class="builder-toolbar-row">
                <div class="builder-control">
                    <label class="highlight-label" for="builder-project">${t('builder.project')}</label>
                    <select id="builder-project" class="search-input builder-select"></select>
                </div>
                <div class="builder-control builder-control-grow">
                    <label class="highlight-label" for="builder-dashboard">${t('builder.dashboard')}</label>
                    <select id="builder-dashboard" class="search-input builder-select"></select>
                </div>
            </div>
            <div class="builder-toolbar-row filter-bar">
                <div class="builder-control">
                    <label class="highlight-label" for="builder-range">${t('builder.range')}</label>
                    <select id="builder-range" class="search-input builder-select">
                        <option value="7d">${t('builder.range7d')}</option>
                        <option value="30d" selected>${t('builder.range30d')}</option>
                        <option value="90d">${t('builder.range90d')}</option>
                        <option value="all">${t('builder.rangeAll')}</option>
                        <option value="custom">${t('builder.rangeCustom')}</option>
                    </select>
                </div>
                <div class="builder-control">
                    <label class="highlight-label" for="builder-granularity">${t('builder.granularity')}</label>
                    <select id="builder-granularity" class="search-input builder-select">
                        <option value="day" selected>${t('builder.day')}</option>
                        <option value="week">${t('builder.week')}</option>
                        <option value="month">${t('builder.month')}</option>
                    </select>
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="builder-from">${t('builder.from')}</label>
                    <input id="builder-from" type="date" class="search-input builder-select">
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="builder-to">${t('builder.to')}</label>
                    <input id="builder-to" type="date" class="search-input builder-select">
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="builder-version">${t('builder.version')}</label>
                    <select id="builder-version" class="search-input builder-select">
                        <option value="">${t('builder.allVersions')}</option>
                    </select>
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="builder-os">${t('builder.os')}</label>
                    <select id="builder-os" class="search-input builder-select">
                        <option value="">${t('builder.allOs')}</option>
                    </select>
                </div>
                <div class="builder-control">
                    <label class="highlight-label" for="builder-lang">${t('builder.language')}</label>
                    <select id="builder-lang" class="search-input builder-select">
                        <option value="ru"${getLang() === 'ru' ? ' selected' : ''}>Русский</option>
                        <option value="en"${getLang() === 'en' ? ' selected' : ''}>English</option>
                    </select>
                </div>
            </div>
            <div class="builder-toolbar-row builder-actions-row">
                <button type="button" class="btn" id="builder-new-template">${t('builder.templates')}</button>
                <button type="button" class="btn" id="builder-refresh">${t('builder.refresh')}</button>
                <button type="button" class="btn" id="builder-metric-config">${t('builder.metricsSettings')}</button>
                <div class="builder-actions-spacer"></div>
                <button type="button" class="btn" id="builder-export-json">${t('builder.exportJson')}</button>
                <button type="button" class="btn" id="builder-import-json">${t('builder.importJson')}</button>
                <button type="button" class="btn btn-danger" id="builder-delete-dashboard" disabled>${t('builder.delete')}</button>
                <button type="button" class="btn" id="builder-save-dashboard">${t('builder.saveDashboard')}</button>
                <button type="button" class="btn btn-primary" id="builder-add-widget">${t('builder.addWidget')}</button>
            </div>
            <div class="builder-status" id="builder-status" role="status" aria-live="polite"></div>
        </div>

        <div id="builder-config-banner" class="config-banner" style="display:none;"></div>

        <div id="builder-grid" class="builder-grid"></div>
    `;

    const grid = container.querySelector('#builder-grid');
    const selectProject = container.querySelector('#builder-project');
    const selectDashboard = container.querySelector('#builder-dashboard');
    const rangeSelect = container.querySelector('#builder-range');
    const granularitySelect = container.querySelector('#builder-granularity');
    const fromInput = container.querySelector('#builder-from');
    const toInput = container.querySelector('#builder-to');
    const versionSelect = container.querySelector('#builder-version');
    const osSelect = container.querySelector('#builder-os');
    const bannerEl = container.querySelector('#builder-config-banner');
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
    let fromDate = '';
    let toDate = '';
    let versionFilter = '';
    let osFilter = '';
    let catalogData = null;
    let catalogError = '';
    let statusTimer = null;
    let renderToken = 0;
    const catalogCache = new Map();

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

    const filtersKey = (projectId) => `fortenlog_dashboard_filters_${projectId || 'default'}`;

    const resetFilters = () => {
        fromDate = '';
        toDate = '';
        versionFilter = '';
        osFilter = '';
        rangeKey = '30d';
    };

    const restoreFilters = (projectId) => {
        resetFilters();
        try {
            const raw = localStorage.getItem(filtersKey(projectId));
            if (!raw) return;
            const parsed = JSON.parse(raw);
            if (!parsed || typeof parsed !== 'object') return;
            if (typeof parsed.from === 'string' && parsed.from) fromDate = parsed.from;
            if (typeof parsed.to === 'string' && parsed.to) toDate = parsed.to;
            if (typeof parsed.version === 'string') versionFilter = parsed.version;
            if (typeof parsed.os === 'string') osFilter = parsed.os;
            if (fromDate || toDate) rangeKey = 'custom';
        } catch (_) {}
    };

    const saveFilters = () => {
        if (!currentProjectId) return;
        try {
            localStorage.setItem(filtersKey(currentProjectId), JSON.stringify({
                from: fromDate,
                to: toDate,
                version: versionFilter,
                os: osFilter
            }));
        } catch (_) {}
    };

    const syncFilterInputs = () => {
        if (fromInput) fromInput.value = fromDate || '';
        if (toInput) toInput.value = toDate || '';
        if (rangeSelect) rangeSelect.value = rangeKey;
        if (versionSelect) versionSelect.value = versionFilter || '';
        if (osSelect) osSelect.value = osFilter || '';
    };

    const updateToolbar = () => {
        if (btnDelete) btnDelete.disabled = !currentDashboardId;
    };

    const getRange = () => {
        const range = { granularity, lang: getLang(), filters: {} };
        let from = fromDate;
        let to = toDate;
        if (!from && !to) {
            const dates = computeDateRange(rangeKey);
            if (dates.from) {
                from = dates.from;
                to = dates.to;
            }
        }
        if (from && to && from > to) {
            const tmp = from;
            from = to;
            to = tmp;
        }
        if (from) range.from = from;
        if (to) range.to = to;
        if (versionFilter) range.filters.version = versionFilter;
        if (osFilter) range.filters.os = osFilter;
        return range;
    };

    // -----------------------------------------------------------------------
    // Metrics catalog and filters
    // -----------------------------------------------------------------------

    const renderConfigBanner = () => {
        if (!bannerEl) return;
        if (catalogError) {
            bannerEl.className = 'config-banner config-error';
            bannerEl.innerHTML = `<strong>${escapeHtml(t('builder.configLoadFailed'))}</strong> ${escapeHtml(catalogError)}`;
            bannerEl.style.display = '';
            return;
        }
        if (!catalogData) {
            bannerEl.style.display = 'none';
            bannerEl.textContent = '';
            return;
        }
        if (catalogData.config_valid === false) {
            bannerEl.className = 'config-banner config-error';
            bannerEl.innerHTML = `<strong>${escapeHtml(t('builder.configInvalidTitle'))}</strong> ${escapeHtml(catalogData.config_error || t('builder.configInvalidText'))}`;
            bannerEl.style.display = '';
            return;
        }
        if (!Array.isArray(catalogData.metrics) || catalogData.metrics.length === 0) {
            bannerEl.className = 'config-banner config-info';
            bannerEl.textContent = t('builder.noConfigHint');
            bannerEl.style.display = '';
            return;
        }
        bannerEl.style.display = 'none';
        bannerEl.textContent = '';
    };

    const applyCatalog = () => {
        const versions = (catalogData && catalogData.filters && Array.isArray(catalogData.filters.versions))
            ? catalogData.filters.versions
            : [];
        const osList = (catalogData && catalogData.filters && Array.isArray(catalogData.filters.os))
            ? catalogData.filters.os
            : [];

        if (versionSelect) {
            const current = versionFilter;
            versionSelect.innerHTML = `<option value="">${escapeHtml(t('builder.allVersions'))}</option>` + versions.map(v =>
                `<option value="${escapeAttr(v)}"${v === current ? ' selected' : ''}>${escapeHtml(v)}</option>`
            ).join('');
            if (current && !versions.includes(current)) versionFilter = '';
            versionSelect.value = versionFilter || '';
        }
        if (osSelect) {
            const current = osFilter;
            osSelect.innerHTML = `<option value="">${escapeHtml(t('builder.allOs'))}</option>` + osList.map(o =>
                `<option value="${escapeAttr(o)}"${o === current ? ' selected' : ''}>${escapeHtml(o)}</option>`
            ).join('');
            if (current && !osList.includes(current)) osFilter = '';
            osSelect.value = osFilter || '';
        }

        const dataRange = catalogData && catalogData.data_range;
        if (fromInput) {
            if (dataRange && dataRange.min) fromInput.min = dataRange.min; else fromInput.removeAttribute('min');
            if (dataRange && dataRange.max) fromInput.max = dataRange.max; else fromInput.removeAttribute('max');
        }
        if (toInput) {
            if (dataRange && dataRange.min) toInput.min = dataRange.min; else toInput.removeAttribute('min');
            if (dataRange && dataRange.max) toInput.max = dataRange.max; else toInput.removeAttribute('max');
        }
        renderConfigBanner();
    };

    const loadCatalog = async (force = false) => {
        if (!currentProjectId) {
            catalogData = null;
            catalogError = '';
            applyCatalog();
            return null;
        }
        const projectIdAtStart = currentProjectId;
        const lang = getLang();
        const key = `${projectIdAtStart}|${lang}`;
        if (!force && catalogCache.has(key)) {
            catalogData = catalogCache.get(key);
            catalogError = '';
            applyCatalog();
            return catalogData;
        }
        const res = await api(`/api/dashboard/metrics/catalog?project_id=${encodeURIComponent(projectIdAtStart)}&lang=${encodeURIComponent(lang)}`);
        if (currentProjectId !== projectIdAtStart) return null;
        if (res.status !== 200) {
            catalogData = null;
            catalogError = res.error || t('builder.requestFailed');
            applyCatalog();
            return null;
        }
        catalogData = res.data && typeof res.data === 'object'
            ? res.data
            : { metrics: [] };
        catalogCache.set(key, catalogData);
        catalogError = '';
        applyCatalog();
        return catalogData;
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
        const baseTitle = copy.title || t('common.untitled');
        const suffix = `(${t('builder.copyLabel')})`;
        const stripped = baseTitle.replace(/\s*\((?:copy|\u041a\u043e\u043f\u0438\u044f)\)\s*$/i, '');
        copy.title = `${stripped} ${suffix}`;
        widgets.splice(index + 1, 0, copy);
        await renderAllWidgets();
        setStatus(t('builder.statusWidgetDuplicated'), 'success');
    };

    const editWidget = async (index) => {
        if (index < 0 || index >= widgets.length) return;
        await configureWidgetModal({
            widgetData: widgets[index],
            editingIndex: index,
            projectsList,
            defaultProjectId: currentProjectId,
            widgets,
            renderAllWidgets,
            catalog: catalogData
        });
    };

    const applyTemplate = async (templateId, replaceExisting = false) => {
        const template = localizeTemplate(DASHBOARD_TEMPLATES.find(tpl => tpl.id === templateId), getLang());
        if (!template) return;
        if (replaceExisting && widgets.length > 0) {
            const ok = window.confirm(t('builder.confirmReplaceTemplate', { count: widgets.length, name: template.name }));
            if (!ok) return;
        }
        const created = createTemplateWidgets(templateId, currentProjectId);
        if (created.length === 0) {
            setStatus(t('builder.statusTemplateNoWidgets'), 'error');
            return;
        }
        widgets = created;
        currentDashboardId = null;
        currentDashboardName = template.name;
        if (selectDashboard) selectDashboard.value = '';
        closeModal();
        await renderAllWidgets();
        setStatus(t('builder.statusTemplateApplied', { name: template.name }), 'success');
    };

    const quickAddPreset = async (presetId) => {
        const widget = createWidgetFromPreset(presetId, currentProjectId);
        if (!widget) return;
        widgets.push(widget);
        await renderAllWidgets();
        setStatus(t('builder.statusWidgetAdded'), 'success');
    };

    // -----------------------------------------------------------------------
    // Empty state and template picker
    // -----------------------------------------------------------------------

    const renderEmptyState = () => {
        const lang = getLang();
        const templates = DASHBOARD_TEMPLATES.map(tpl => localizeTemplate(tpl, lang));
        const presets = WIDGET_PRESETS.map(preset => localizePreset(preset, lang));
        const templatesHtml = templates.map(tpl => `
            <div class="template-card" data-template="${escapeAttr(tpl.id)}" style="--preset-accent:${escapeAttr(tpl.accent || '#6c5ce7')}">
                ${previewMarkup(tpl.preview)}
                <div class="template-card-body">
                    <div class="template-title">${escapeHtml(tpl.name)}</div>
                    <div class="template-desc">${escapeHtml(tpl.description)}</div>
                    <div class="template-meta">${t('builder.widgetsCount', { count: tpl.presets.length })}</div>
                </div>
                <button type="button" class="btn btn-primary btn-sm template-use" data-template="${escapeAttr(tpl.id)}">${t('builder.useTemplate')}</button>
            </div>
        `).join('');

        const quickPresetsHtml = presets.map(preset => `
            <button type="button" class="quick-preset" data-preset="${escapeAttr(preset.id)}" style="--preset-accent:${escapeAttr(preset.accent || '#6c5ce7')}">
                ${previewMarkup(preset.preview)}
                <span class="quick-preset-title">${escapeHtml(preset.title)}</span>
                <span class="quick-preset-badge">${escapeHtml(preset.badge || t('picker.badgeWidget'))}</span>
            </button>
        `).join('');

        grid.innerHTML = `
            <div class="builder-empty">
                <div class="builder-empty-head">
                    <h2>${t('builder.emptyTitle')}</h2>
                    <p>${t('builder.emptyText')}</p>
                </div>
                <div class="builder-templates">${templatesHtml}</div>
                <div class="builder-start-row">
                    <button type="button" class="btn" id="builder-empty-add">${t('builder.emptyAdd')}</button>
                    <button type="button" class="btn btn-ghost" id="builder-empty-save">${t('builder.emptySave')}</button>
                </div>
                <div class="builder-section-head">
                    <h3>${t('builder.quickWidgets')}</h3>
                    <span class="builder-section-hint">${t('builder.quickHint')}</span>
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
        const lang = getLang();
        const templates = DASHBOARD_TEMPLATES.map(tpl => localizeTemplate(tpl, lang));
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${t('builder.templatesTitle')}</h2>
                        <p class="wm-subtitle">${t('builder.templatesSubtitle')}</p>
                    </div>
                    <button class="wm-close" id="tpl-close" type="button" aria-label="${escapeAttr(t('common.close'))}">✕</button>
                </div>
                <div class="wm-body">
                    <div class="builder-templates builder-templates-modal">
                        ${templates.map(tpl => `
                            <div class="template-card" data-template="${escapeAttr(tpl.id)}" style="--preset-accent:${escapeAttr(tpl.accent || '#6c5ce7')}">
                                ${previewMarkup(tpl.preview)}
                                <div class="template-card-body">
                                    <div class="template-title">${escapeHtml(tpl.name)}</div>
                                    <div class="template-desc">${escapeHtml(tpl.description)}</div>
                                    <div class="template-meta">${t('builder.widgetsCount', { count: tpl.presets.length })}</div>
                                </div>
                                <button type="button" class="btn btn-primary btn-sm template-use" data-template="${escapeAttr(tpl.id)}">${t('builder.useTemplate')}</button>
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
        const suggested = currentDashboardName || t('builder.dashboardNamePlaceholder');
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${currentDashboardId ? t('builder.saveDashboardTitle') : t('builder.newDashboard')}</h2>
                        <p class="wm-subtitle">${t('builder.widgetsProjectMeta', { count: widgets.length, project: currentProjectId || '—' })}</p>
                    </div>
                    <button class="wm-close" id="sd-close" type="button" aria-label="${escapeAttr(t('common.close'))}">✕</button>
                </div>
                <div class="wm-body">
                    <div class="wm-field">
                        <label class="wm-label" for="sd-name">${t('builder.dashboardName')}</label>
                        <input class="search-input" id="sd-name" type="text" maxlength="120" value="${escapeAttr(suggested)}" placeholder="${escapeAttr(t('builder.dashboardNamePlaceholder'))}">
                    </div>
                    <div class="wm-error" id="sd-error" role="alert" style="display:none;"></div>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="sd-cancel" type="button">${t('common.cancel')}</button>
                    <button class="btn btn-primary" id="sd-save" type="button">${t('builder.saveDashboard')}</button>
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
            if (!name) { showError(t('builder.errorNoName')); return; }
            if (!currentProjectId) { showError(t('builder.errorNoProject')); return; }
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
                showError(t('builder.statusDashboardSaveFailed', { error: res.error ? `: ${res.error}` : '' }));
                return;
            }
            if (res.data && res.data.id) currentDashboardId = res.data.id;
            currentDashboardName = name;
            saveState();
            closeModal();
            await refreshDashboards({ preserveDraft: true });
            updateToolbar();
            setStatus(t('builder.statusDashboardSaved'), 'success');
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
                    <button class="wm-close" id="je-close" type="button" aria-label="${escapeAttr(t('common.close'))}">✕</button>
                </div>
                <div class="wm-body">
                    <div class="wm-field">
                        <label class="wm-label" for="je-textarea">JSON</label>
                        <textarea class="search-input wm-json-textarea" id="je-textarea" spellcheck="false" placeholder="${escapeAttr(t('builder.jsonPlaceholder'))}">${escapeHtml(initial || '')}</textarea>
                    </div>
                    <div class="wm-error" id="je-error" role="alert" style="display:none;"></div>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="je-cancel" type="button">${t('common.close')}</button>
                    <button class="btn btn-primary" id="je-apply" type="button">${escapeHtml(applyLabel || t('common.apply'))}</button>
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
                showError(t('builder.errorInvalidJson', { error: e.message }));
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
            name: currentDashboardName || t('builder.untitledDashboard'),
            widgets: serializeWidgets()
        };
        const initial = JSON.stringify(payload, null, 2);
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${t('builder.exportTitle')}</h2>
                        <p class="wm-subtitle">${t('builder.exportSubtitle')}</p>
                    </div>
                    <button class="wm-close" id="ex-close" type="button" aria-label="${escapeAttr(t('common.close'))}">✕</button>
                </div>
                <div class="wm-body">
                    <textarea class="search-input wm-json-textarea" id="ex-textarea" readonly spellcheck="false">${escapeHtml(initial)}</textarea>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="ex-close-btn" type="button">${t('common.close')}</button>
                    <button class="btn btn-primary" id="ex-copy" type="button">${t('builder.copyToClipboard')}</button>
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
                setStatus(t('builder.statusJsonCopied'), 'success');
            } catch (_) {
                textarea.select();
                try { document.execCommand('copy'); setStatus(t('builder.statusJsonCopied'), 'success'); }
                catch (__) { setStatus(t('builder.statusCopyManually'), 'error'); }
            }
        };
    };

    const importJson = () => {
        openJsonEditor({
            title: t('builder.importTitle'),
            subtitle: t('builder.importSubtitle'),
            initial: '',
            applyLabel: t('builder.importLabel'),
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
                        return t('builder.errorItem', { index: i + 1, message: e.message });
                    }
                }
                if (normalized.length === 0) return t('builder.errorNoWidgets');
                if (importedName || (parsed && typeof parsed === 'object' && Array.isArray(parsed.widgets))) {
                    widgets = normalized;
                    currentDashboardId = null;
                    currentDashboardName = importedName || currentDashboardName || '';
                    if (selectDashboard) selectDashboard.value = '';
                } else {
                    widgets.push(...normalized);
                }
                renderAllWidgets();
                setStatus(t('builder.statusImported', { count: normalized.length }), 'success');
                return '';
            }
        });
    };

    const editJsonWidget = (index) => {
        if (index < 0 || index >= widgets.length) return;
        openJsonEditor({
            title: t('builder.widgetJsonTitle'),
            subtitle: t('builder.widgetJsonSubtitle'),
            initial: JSON.stringify(widgets[index], null, 2),
            applyLabel: t('builder.applyWidget'),
            onApply: (parsed) => {
                let normalized;
                try {
                    normalized = validateWidgetJSON(parsed, currentProjectId);
                } catch (e) {
                    return e.message;
                }
                widgets[index] = normalized;
                renderAllWidgets();
                setStatus(t('builder.statusWidgetUpdated'), 'success');
                return '';
            }
        });
    };

    // -----------------------------------------------------------------------
    // Render and data loading
    // -----------------------------------------------------------------------

    const isKpiWidget = (w) => {
        if (!w) return false;
        if (w.engine === CATALOG_ENGINE) {
            if (w.kind === 'kpi' || w.chart === 'kpi') return true;
            const metric = catalogData && Array.isArray(catalogData.metrics)
                ? catalogData.metrics.find(m => m && m.id === w.metricId)
                : null;
            return Boolean(metric && (metric.kind === 'kpi' || metric.chart === 'kpi'));
        }
        if (w.engine === 'legacy') return w.chartType === 'kpi';
        return Boolean(w.metric && (w.metric.kind === 'kpi' || w.metric.chart === 'kpi'));
    };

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

        const order = widgets.map((_, index) => index).sort((a, b) => {
            const ka = isKpiWidget(widgets[a]) ? 0 : 1;
            const kb = isKpiWidget(widgets[b]) ? 0 : 1;
            return ka - kb || a - b;
        });
        await Promise.all(order.map(idx => buildWidgetDOM({ w: widgets[idx], idx, grid, callbacks })));
        if (token !== renderToken) return;
    };

    const normalizeDashboardConfig = (config) => {
        let raw = config;
        if (typeof raw === 'string') {
            try { raw = JSON.parse(raw); } catch (_) { raw = []; }
        }
        if (raw && !Array.isArray(raw) && typeof raw === 'object' && Array.isArray(raw.widgets)) {
            raw = raw.widgets;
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
            setStatus(t('builder.statusDashboardsLoadFailed', { error: res.error ? `: ${res.error}` : '' }), 'error');
            return;
        }
        dashboardsList = Array.isArray(res.data) ? res.data : [];
        // Prefer dashboards bound to the selected project over global (project_id = null) ones.
        dashboardsList.sort((a, b) => Number(b.project_id === currentProjectId) - Number(a.project_id === currentProjectId));
        if (selectDashboard) {
            selectDashboard.innerHTML = `<option value="">${t('builder.newBlankDashboard')}</option>` + dashboardsList.map(d => {
                const selected = d.id === currentDashboardId ? ' selected' : '';
                return `<option value="${escapeAttr(d.id)}"${selected}>${escapeHtml(d.name || t('builder.untitledDashboard'))}</option>`;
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
        catalogData = null;
        catalogError = '';
        if (selectProject) selectProject.value = projectId || '';
        restoreFilters(currentProjectId);
        syncFilterInputs();
        if (!currentProjectId) {
            renderConfigBanner();
            grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>${t('builder.noProjectSelectedTitle')}</h2><p>${t('builder.noProjectSelectedText')}</p></div></div>`;
            return;
        }
        grid.innerHTML = `<div class="builder-loading"><span class="spinner"></span><span>${t('builder.loadingDashboards')}</span></div>`;
        await loadCatalog();
        await refreshDashboards();
        await renderAllWidgets();
    };

    // -----------------------------------------------------------------------
    // Widget add flow
    // -----------------------------------------------------------------------

    const addWidget = async () => {
        if (!currentProjectId) {
            setStatus(t('builder.statusChooseProject'), 'error');
            return;
        }
        if (!catalogData) await loadCatalog();
        const catalog = catalogData || { metrics: [] };
        openPresetPicker({
            projectId: currentProjectId,
            catalog,
            onUsePreset: async (presetId) => {
                const widget = createWidgetFromPreset(presetId, currentProjectId);
                if (!widget) return;
                widgets.push(widget);
                closeModal();
                await renderAllWidgets();
                setStatus(t('builder.statusWidgetAdded'), 'success');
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
                    renderAllWidgets,
                    catalog
                });
            },
            onUseCatalogMetric: async (metric) => {
                const widget = createWidgetFromCatalogMetric(metric, currentProjectId);
                if (!widget) return;
                widgets.push(widget);
                closeModal();
                await renderAllWidgets();
                setStatus(t('builder.statusWidgetAdded'), 'success');
            },
            onEditCatalogMetric: async (metric) => {
                const widget = createWidgetFromCatalogMetric(metric, currentProjectId);
                if (!widget) return;
                await configureWidgetModal({
                    widgetData: widget,
                    editingIndex: null,
                    projectsList,
                    defaultProjectId: currentProjectId,
                    widgets,
                    renderAllWidgets,
                    catalog
                });
            },
            onBlank: async () => {
                await configureWidgetModal({
                    widgetData: null,
                    editingIndex: null,
                    projectsList,
                    defaultProjectId: currentProjectId,
                    widgets,
                    renderAllWidgets,
                    catalog
                });
            }
        });
    };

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

    const openMetricConfigModal = async () => {
        if (!currentProjectId) {
            setStatus(t('builder.statusChooseProject'), 'error');
            return;
        }
        const projectId = currentProjectId;
        const content = openModal(`
            <div class="wm-shell">
                <div class="modal-header">
                    <div>
                        <h2>${escapeHtml(t('builder.configModalTitle'))}</h2>
                        <p class="wm-subtitle">${escapeHtml(t('builder.configModalSubtitle'))}</p>
                    </div>
                    <button class="wm-close" id="mc-close" type="button" aria-label="${escapeAttr(t('common.close'))}">✕</button>
                </div>
                <div class="wm-body">
                    <div class="wm-field">
                        <label class="wm-label" for="mc-textarea">JSON</label>
                        <textarea class="search-input wm-json-textarea" id="mc-textarea" spellcheck="false" placeholder="${escapeAttr(t('builder.configPlaceholder'))}"></textarea>
                    </div>
                    <div class="wm-hint" id="mc-status"></div>
                    <div class="wm-error" id="mc-error" role="alert" style="display:none;"></div>
                </div>
                <div class="wm-footer">
                    <button class="btn" id="mc-load" type="button">${escapeHtml(t('builder.configLoad'))}</button>
                    <button class="btn" id="mc-cancel" type="button">${escapeHtml(t('common.close'))}</button>
                    <button class="btn btn-primary" id="mc-save" type="button">${escapeHtml(t('common.save'))}</button>
                </div>
            </div>
        `, true);
        if (!content) return;
        const textarea = content.querySelector('#mc-textarea');
        const errorEl = content.querySelector('#mc-error');
        const statusLine = content.querySelector('#mc-status');
        const showError = (msg) => {
            errorEl.textContent = msg || '';
            errorEl.style.display = msg ? '' : 'none';
        };
        const showStatus = (msg) => {
            statusLine.textContent = msg || '';
        };
        const loadConfig = async () => {
            showError('');
            showStatus('');
            const res = await api(`/api/dashboard/metrics/config?project_id=${encodeURIComponent(projectId)}`);
            if (res.status !== 200) {
                showError(`${t('builder.configLoadFailed')}${res.error ? `: ${res.error}` : ` (${res.status})`}`);
                return;
            }
            const data = res.data || {};
            textarea.value = JSON.stringify(data.config !== undefined ? data.config : {}, null, 2);
            if (data.valid === false) {
                showError(data.error || t('builder.configStatusInvalid'));
                return;
            }
            const count = data.config && Array.isArray(data.config.metrics) ? data.config.metrics.length : 0;
            showStatus(`${t('builder.configStatusValid')} · ${t('builder.configMetricsCount', { count })}`);
        };
        content.querySelector('#mc-close').onclick = closeModal;
        content.querySelector('#mc-cancel').onclick = closeModal;
        content.querySelector('#mc-load').onclick = () => loadConfig();
        content.querySelector('#mc-save').onclick = async () => {
            showError('');
            showStatus('');
            let parsed;
            try {
                parsed = JSON.parse(textarea.value);
            } catch (e) {
                showError(t('builder.errorInvalidJson', { error: e.message }));
                return;
            }
            const res = await api('/api/dashboard/metrics/config', {
                method: 'POST',
                body: JSON.stringify({ project_id: projectId, config: parsed })
            });
            if (res.status !== 200) {
                showError(`${t('builder.configSaveFailed')}${res.error ? `: ${res.error}` : ` (${res.status})`}`);
                return;
            }
            const data = res.data || {};
            if (data.success !== true) {
                showError(data.error || t('builder.configSaveFailed'));
                return;
            }
            showStatus(`${t('builder.configSaved')} · ${t('builder.configMetricsCount', { count: data.metrics || 0 })}`);
            catalogCache.clear();
            await loadCatalog(true);
            await renderAllWidgets();
            setStatus(t('builder.configSaved'), 'success');
        };
        await loadConfig();
    };

    rangeSelect.onchange = async () => {
        rangeKey = rangeSelect.value;
        if (rangeKey !== 'custom') {
            fromDate = '';
            toDate = '';
            if (fromInput) fromInput.value = '';
            if (toInput) toInput.value = '';
        }
        saveFilters();
        await renderAllWidgets();
        setStatus(t('builder.statusRangeUpdated'));
    };

    if (fromInput) fromInput.onchange = async () => {
        fromDate = fromInput.value || '';
        toDate = toInput ? toInput.value : toDate;
        if (fromDate || toDate) {
            rangeKey = 'custom';
        } else if (rangeKey === 'custom') {
            rangeKey = '30d';
        }
        if (rangeSelect) rangeSelect.value = rangeKey;
        saveFilters();
        await renderAllWidgets();
        setStatus(t('builder.statusFiltersUpdated'));
    };
    if (toInput) toInput.onchange = async () => {
        toDate = toInput.value || '';
        fromDate = fromInput ? fromInput.value : fromDate;
        if (fromDate || toDate) {
            rangeKey = 'custom';
        } else if (rangeKey === 'custom') {
            rangeKey = '30d';
        }
        if (rangeSelect) rangeSelect.value = rangeKey;
        saveFilters();
        await renderAllWidgets();
        setStatus(t('builder.statusFiltersUpdated'));
    };

    if (versionSelect) versionSelect.onchange = async () => {
        versionFilter = versionSelect.value || '';
        saveFilters();
        await renderAllWidgets();
        setStatus(t('builder.statusFiltersUpdated'));
    };
    if (osSelect) osSelect.onchange = async () => {
        osFilter = osSelect.value || '';
        saveFilters();
        await renderAllWidgets();
        setStatus(t('builder.statusFiltersUpdated'));
    };

    granularitySelect.onchange = async () => {
        granularity = granularitySelect.value;
        await renderAllWidgets();
        setStatus(t('builder.statusGranularityUpdated'));
    };

    const langSelect = container.querySelector('#builder-lang');
    if (langSelect) {
        langSelect.onchange = async () => {
            const keepProject = currentProjectId;
            setLang(langSelect.value);
            setFormatLang(getLang());
            syncDocumentLang();
            await renderDashboardBuilder(keepProject);
        };
    }

    container.querySelector('#builder-refresh').onclick = async () => {
        await loadCatalog(true);
        await renderAllWidgets();
        setStatus(t('builder.statusDataRefreshed'));
    };
    container.querySelector('#builder-new-template').onclick = () => openTemplatePicker();
    container.querySelector('#builder-metric-config').onclick = () => openMetricConfigModal();
    container.querySelector('#builder-add-widget').onclick = () => addWidget();
    container.querySelector('#builder-save-dashboard').onclick = () => {
        if (!currentProjectId) {
            setStatus(t('builder.statusChooseProject'), 'error');
            return;
        }
        openSaveDialog();
    };
    container.querySelector('#builder-export-json').onclick = () => exportJson();
    container.querySelector('#builder-import-json').onclick = () => importJson();

    btnDelete.onclick = async () => {
        if (!currentDashboardId) return;
        const ok = window.confirm(t('builder.confirmDeleteDashboard', { name: currentDashboardName || t('builder.untitledDashboard') }));
        if (!ok) return;
        const res = await api(`/api/dashboards/${encodeURIComponent(currentDashboardId)}`, { method: 'DELETE' });
        if (res.status !== 200 && res.status !== 204) {
            setStatus(t('builder.statusDashboardDeleteFailed', { error: res.error ? `: ${res.error}` : '' }), 'error');
            return;
        }
        clearDraft(currentProjectId);
        currentDashboardId = null;
        currentDashboardName = '';
        widgets = [];
        await refreshDashboards({ newBlank: true });
        await renderAllWidgets();
        setStatus(t('builder.statusDashboardDeleted'), 'success');
    };


    // -----------------------------------------------------------------------
    // Initialization
    // -----------------------------------------------------------------------

    const projectsRes = await api('/api/settings/projects');
    if (projectsRes.status !== 200) {
        grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>${t('builder.projectsLoadFailedTitle')}</h2><p>${escapeHtml(projectsRes.error || t('builder.requestFailed'))}</p></div></div>`;
        return;
    }
    projectsList = Array.isArray(projectsRes.data) ? projectsRes.data : [];
    if (selectProject) {
        selectProject.innerHTML = projectsList.length > 0
            ? projectsList.map(p => `<option value="${escapeAttr(p.id)}">${escapeHtml(p.name || p.id)}</option>`).join('')
            : `<option value="">${t('builder.noProjectsAvailable')}</option>`;
    }
    if (projectsList.length === 0) {
        grid.innerHTML = `<div class="builder-empty"><div class="builder-empty-head"><h2>${t('builder.noProjectsTitle')}</h2><p>${t('builder.noProjectsText')}</p></div></div>`;
        return;
    }
    const preferredCandidate = preferredProjectId || store.currentProjectId;
    const preferred = preferredCandidate && projectsList.some(p => p.id === preferredCandidate)
        ? preferredCandidate
        : projectsList[0].id;
    await loadProject(preferred);
}
