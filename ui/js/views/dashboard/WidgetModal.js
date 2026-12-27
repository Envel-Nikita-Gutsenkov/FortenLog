import { escapeHtml, escapeAttr } from '../../utils.js';
import { api } from '../../api.js';
import {
    WIDGET_ENGINE,
    CATALOG_ENGINE,
    PALETTES,
    UNITS,
    DIMENSIONS,
    CONDITION_FIELDS,
    CONDITION_OPS,
    allowedChartsForQuery,
    allowedChartsForKind,
    WIDGET_PRESETS,
    PRESET_CATEGORIES,
    createWidgetFromPreset,
    normalizeWidget,
    validateWidgetDraft,
    previewClass
} from './presets.js';
import {
    t,
    getLang,
    localizePreset,
    categoryLabel,
    chartLabel,
    paletteLabel,
    localizeUnits,
    localizeDimensions,
    localizeConditionFields,
    localizeConditionOps,
    localizedQueryTypes,
    tItem
} from './i18n.js';

// ---------------------------------------------------------------------------
// Modal plumbing
// ---------------------------------------------------------------------------

let escHandler = null;

export function openModal(html, wide = false) {
    const overlay = document.getElementById('modal-overlay');
    const content = document.getElementById('modal-content');
    if (!overlay || !content) return null;
    if (escHandler) document.removeEventListener('keydown', escHandler);
    escHandler = (e) => {
        if (e.key === 'Escape') closeModal();
    };
    document.addEventListener('keydown', escHandler);
    content.classList.toggle('wide', wide);
    content.innerHTML = html;
    overlay.style.display = 'flex';
    return content;
}

export function closeModal() {
    const overlay = document.getElementById('modal-overlay');
    const content = document.getElementById('modal-content');
    if (overlay) overlay.style.display = 'none';
    if (content) {
        content.innerHTML = '';
        content.classList.remove('wide');
    }
    if (escHandler) {
        document.removeEventListener('keydown', escHandler);
        escHandler = null;
    }
}

function optionsHtml(items, selected) {
    return items.map(item => {
        const value = item.id !== undefined ? item.id : item;
        const label = item.name !== undefined ? item.name : item;
        const sel = String(value) === String(selected) ? ' selected' : '';
        return `<option value="${escapeAttr(value)}"${sel}>${escapeHtml(label)}</option>`;
    }).join('');
}

function previewMarkup(preview) {
    return `<div class="preset-preview ${previewClass(preview)}" aria-hidden="true">
        <span class="pp-line pp-1"></span><span class="pp-line pp-2"></span><span class="pp-line pp-3"></span>
        <span class="pp-dot pp-4"></span>
    </div>`;
}

// ---------------------------------------------------------------------------
// Preset picker
// ---------------------------------------------------------------------------

export function openPresetPicker({ projectId, catalog = null, onUsePreset, onEditPreset, onBlank, onUseCatalogMetric, onEditCatalogMetric }) {
    const lang = getLang();
    const content = openModal(`
        <div class="wm-shell">
            <div class="modal-header">
                <div>
                    <h2>${t('picker.title', {}, lang)}</h2>
                    <p class="wm-subtitle">${t('picker.subtitle', {}, lang)}</p>
                </div>
                <button class="wm-close" id="wm-picker-close" type="button" aria-label="${escapeAttr(t('common.close', {}, lang))}">✕</button>
            </div>
            <div class="wm-picker-toolbar">
                <input id="wm-picker-search" class="search-input wm-search" type="search" placeholder="${escapeAttr(t('picker.search', {}, lang))}" autocomplete="off">
                <div class="wm-chips" id="wm-picker-categories"></div>
            </div>
            <div class="wm-picker-grid" id="wm-picker-grid"></div>
            <div class="wm-footer">
                <button class="btn" id="wm-picker-blank" type="button">${t('picker.blank', {}, lang)}</button>
                <button class="btn" id="wm-picker-cancel" type="button">${t('common.cancel', {}, lang)}</button>
            </div>
        </div>
    `, true);
    if (!content) return;

    let activeCategory = 'all';
    let search = '';
    let catalogMetrics = (catalog && Array.isArray(catalog.metrics)) ? catalog.metrics.slice() : [];
    const catalogLoaded = Boolean(catalog && Array.isArray(catalog.metrics));

    const grid = content.querySelector('#wm-picker-grid');
    const chips = content.querySelector('#wm-picker-categories');
    const searchInput = content.querySelector('#wm-picker-search');

    const renderChips = () => {
        const categories = PRESET_CATEGORIES.map(cat => ({
            id: cat.id,
            name: categoryLabel(cat.id, lang) || cat.name,
            count: cat.id === 'all'
                ? WIDGET_PRESETS.length
                : WIDGET_PRESETS.filter(p => p.category === cat.id).length
        }));
        if (projectId) {
            categories.push({ id: 'catalog', name: t('picker.categoryCatalog', {}, lang), count: catalogMetrics.length });
        }
        chips.innerHTML = categories.map(cat => {
            const active = cat.id === activeCategory ? ' active' : '';
            return `<button type="button" class="wm-chip${active}" data-category="${escapeAttr(cat.id)}">${escapeHtml(cat.name)} <span>${cat.count}</span></button>`;
        }).join('');
        chips.querySelectorAll('.wm-chip').forEach(btn => {
            btn.onclick = () => {
                activeCategory = btn.dataset.category || 'all';
                renderChips();
                renderGrid();
            };
        });
    };

    const renderGrid = () => {
        const term = search.trim().toLowerCase();
        if (activeCategory === 'catalog') {
            if (catalogLoaded && catalogMetrics.length === 0) {
                grid.innerHTML = `<div class="wm-empty">${t('picker.projectMetricsEmpty', {}, lang)}</div>`;
                return;
            }
            const list = catalogMetrics.filter(metric => {
                if (!term) return true;
                return `${metric.title || ''} ${metric.description || ''} ${metric.id || ''}`.toLowerCase().includes(term);
            });
            if (list.length === 0) {
                grid.innerHTML = `<div class="wm-empty">${t('picker.noMetricsSearch', {}, lang)}</div>`;
                return;
            }
            grid.innerHTML = list.map(metric => `
                <div class="preset-card catalog-card" data-metric-id="${escapeAttr(metric.id)}">
                    <div class="preset-card-body">
                        <div class="preset-card-head">
                            <span class="preset-badge">${escapeHtml(tItem('badge', metric.kind || 'KPI', metric.kind || 'KPI', lang))}</span>
                            <span class="preset-cat">${escapeHtml(metric.section || metric.section_id || '')}</span>
                        </div>
                        <div class="preset-title">${escapeHtml(metric.title || metric.id)}</div>
                        <div class="preset-desc">${escapeHtml(metric.description || metric.formula || metric.id)}</div>
                    </div>
                    <div class="preset-actions">
                        <button type="button" class="btn btn-sm preset-add" data-action="add">+ ${t('picker.add', {}, lang)}</button>
                        <button type="button" class="btn btn-sm preset-customize" data-action="customize">${t('picker.customize', {}, lang)}</button>
                    </div>
                </div>
            `).join('');
            grid.querySelectorAll('.catalog-card').forEach(card => {
                const metric = catalogMetrics.find(m => m.id === card.dataset.metricId);
                if (!metric) return;
                card.querySelector('[data-action="add"]').onclick = (e) => {
                    e.stopPropagation();
                    if (onUseCatalogMetric) onUseCatalogMetric(metric);
                };
                card.querySelector('[data-action="customize"]').onclick = (e) => {
                    e.stopPropagation();
                    if (onEditCatalogMetric) onEditCatalogMetric(metric);
                };
                card.onclick = () => { if (onEditCatalogMetric) onEditCatalogMetric(metric); };
            });
            return;
        }

        const list = WIDGET_PRESETS
            .map(preset => localizePreset(preset, lang))
            .filter(preset => {
                if (activeCategory !== 'all' && preset.category !== activeCategory) return false;
                if (!term) return true;
                return `${preset.title || ''} ${preset.description || ''} ${preset.badge || ''}`.toLowerCase().includes(term);
            });
        if (list.length === 0) {
            grid.innerHTML = `<div class="wm-empty">${t('picker.empty', {}, lang)}</div>`;
            return;
        }
        grid.innerHTML = list.map(preset => `
            <div class="preset-card" data-preset="${escapeAttr(preset.id)}" style="--preset-accent:${escapeAttr(preset.accent || '#6c5ce7')}">
                ${previewMarkup(preset.preview)}
                <div class="preset-card-body">
                    <div class="preset-card-head">
                        <span class="preset-badge">${escapeHtml(preset.badge || t('picker.badgeWidget', {}, lang))}</span>
                        <span class="preset-cat">${escapeHtml(preset.categoryName || categoryLabel(preset.category, lang))}</span>
                    </div>
                    <div class="preset-title">${escapeHtml(preset.title)}</div>
                    <div class="preset-desc">${escapeHtml(preset.description)}</div>
                </div>
                <div class="preset-actions">
                    <button type="button" class="btn btn-sm preset-add" data-action="add">+ ${t('picker.add', {}, lang)}</button>
                    <button type="button" class="btn btn-sm preset-customize" data-action="customize">${t('picker.customize', {}, lang)}</button>
                </div>
            </div>
        `).join('');

        grid.querySelectorAll('.preset-card').forEach(card => {
            const id = card.dataset.preset;
            card.querySelector('[data-action="add"]').onclick = (e) => {
                e.stopPropagation();
                if (onUsePreset) onUsePreset(id);
            };
            card.querySelector('[data-action="customize"]').onclick = (e) => {
                e.stopPropagation();
                if (onEditPreset) onEditPreset(id);
            };
            card.onclick = () => {
                if (onEditPreset) onEditPreset(id);
            };
        });
    };

    const loadCatalog = async () => {
        if (!projectId || catalogLoaded) {
            renderChips();
            renderGrid();
            return;
        }
        try {
            const res = await api(`/api/dashboard/metrics/catalog?project_id=${encodeURIComponent(projectId)}&lang=${encodeURIComponent(lang)}`);
            if (res.status === 200 && res.data && Array.isArray(res.data.metrics)) {
                catalogMetrics = res.data.metrics;
            }
        } catch (_) {
            catalogMetrics = [];
        }
        renderChips();
        renderGrid();
    };

    searchInput.oninput = () => {
        search = searchInput.value;
        renderGrid();
    };
    content.querySelector('#wm-picker-close').onclick = closeModal;
    content.querySelector('#wm-picker-cancel').onclick = closeModal;
    content.querySelector('#wm-picker-blank').onclick = () => {
        if (onBlank) onBlank();
    };

    renderChips();
    renderGrid();
    loadCatalog();
    searchInput.focus();
}

// ---------------------------------------------------------------------------
// Query defaults and templates
// ---------------------------------------------------------------------------

function selector() {
    return { events: ['*'] };
}

function defaultQueryFor(type) {
    switch (type) {
        case 'funnel':
            return {
                type,
                steps: [
                    { label: 'Step 1', events: ['*'] },
                    { label: 'Step 2', events: ['*'] }
                ]
            };
        case 'retention':
            return { type, days: [1, 7, 30] };
        case 'latest_distribution':
            return { type, dimension: 'os', limit: 8, unknown_label: true };
        case 'distribution':
            return { type, dimension: 'name', limit: 10 };
        case 'error_free_users':
            return {
                type,
                active: selector(),
                errors: { events: ['*'], event_kind: 'sentry' }
            };
        case 'ratio_series':
            return { type, label: 'Ratio', numerator: selector(), denominator: selector() };
        case 'paired_outcomes':
            return { type, start: selector(), end: selector() };
        case 'cumulative_delta':
            return { type, counters: [{ label: 'Count', field: 'value' }] };
        case 'sum_series':
            return { type, fields: ['duration_ms'] };
        case 'sum_rows':
            return { type, rows: [{ label: 'Row 1', fields: ['duration_ms'] }] };
        case 'percent_of_sum':
            return { type, numerator_fields: ['a'], denominator_fields: ['b'] };
        case 'stats':
            return { type, field: 'duration_ms', percentiles: [50, 95] };
        case 'count_series':
            return { type, events: ['*'] };
        default:
            return { type, events: ['*'] };
    }
}

function defaultsForType(type) {
    if (['unique_users', 'current_version_share', 'error_free_users', 'percent_of_sum'].includes(type)) {
        return { kind: 'kpi', chart: 'kpi', unit: 'count' };
    }
    if (type === 'funnel') return { kind: 'funnel', chart: 'funnel', unit: 'count' };
    if (type === 'retention') return { kind: 'retention', chart: 'table', unit: 'percent' };
    if (type === 'stats') return { kind: 'stats', chart: 'table', unit: 'count' };
    if (['distribution', 'latest_distribution', 'sum_rows'].includes(type)) {
        return { kind: 'distribution', chart: 'bar', unit: 'count' };
    }
    if (['paired_outcomes'].includes(type)) return { kind: 'outcomes', chart: 'bar', unit: 'percent' };
    if (['unique_users_series', 'new_returning'].includes(type)) {
        return { kind: 'timeseries', chart: 'line', unit: 'users' };
    }
    return { kind: 'timeseries', chart: 'line', unit: 'count' };
}

// ---------------------------------------------------------------------------
// Query editor helpers
// ---------------------------------------------------------------------------

function parseEvents(value) {
    const parts = String(value || '')
        .split(',')
        .map(s => s.trim())
        .filter(Boolean);
    if (parts.length === 0 || parts.includes('*')) return ['*'];
    return Array.from(new Set(parts));
}

function parseNumberList(value, fallback = []) {
    const nums = String(value || '')
        .split(',')
        .map(s => Number(s.trim()))
        .filter(n => Number.isFinite(n));
    return nums.length > 0 ? nums : fallback;
}

function parseStringList(value) {
    return String(value || '')
        .split(',')
        .map(s => s.trim())
        .filter(Boolean);
}

// ---------------------------------------------------------------------------
// Legacy widget helpers
// ---------------------------------------------------------------------------

function legacyFiltersToConditions(filters) {
    const map = {
        event_type: 'name',
        event: 'name',
        level: 'kind',
        os: 'os',
        version: 'version',
        arch: 'arch',
        os_version: 'os_version',
        ram_bytes: 'ram_bytes'
    };
    const out = [];
    (Array.isArray(filters) ? filters : []).forEach(f => {
        if (!f || !f.column) return;
        const field = map[f.column] || `prop:${f.column}`;
        const op = CONDITION_OPS.some(o => o.id === f.op) ? f.op : 'eq';
        out.push({ field, op, value: f.value === undefined ? '' : String(f.value) });
    });
    return out;
}

function upgradeLegacyWidget(w, projectId) {
    const conditions = legacyFiltersToConditions(w.filters);
    const baseSelector = () => {
        const sel = { events: ['*'] };
        if (w.metric === 'errors') sel.event_kind = 'sentry';
        if (conditions.length) sel.conditions = conditions;
        return sel;
    };

    let type = 'distribution';
    let query = { type, dimension: w.dimension === 'event_type' ? 'name' : (w.dimension || 'name'), limit: 10, ...baseSelector() };
    let chart = ['pie', 'doughnut', 'bar', 'line'].includes(w.chartType) ? w.chartType : 'bar';
    let unit = 'count';
    let kind = 'distribution';

    if (w.metric === 'unique_users') {
        if (w.chartType === 'kpi') {
            type = 'unique_users';
            query = { type, ...baseSelector() };
            chart = 'kpi';
            kind = 'kpi';
            unit = 'users';
        } else {
            type = 'unique_users_series';
            query = { type, ...baseSelector() };
            chart = chart === 'bar' ? 'bar' : 'line';
            kind = 'timeseries';
            unit = 'users';
        }
    } else if (w.chartType === 'kpi') {
        type = 'count_series';
        query = { type, ...baseSelector() };
        chart = 'kpi';
        kind = 'kpi';
        unit = 'count';
    } else if (w.metric === 'errors' || w.chartType === 'line') {
        type = 'count_series';
        query = { type, ...baseSelector() };
        chart = w.chartType === 'line' ? 'line' : 'bar';
        kind = 'timeseries';
        unit = 'count';
    } else {
        query = { type, dimension: w.dimension === 'event_type' ? 'name' : (w.dimension || 'name'), limit: 10, ...baseSelector() };
        chart = ['pie', 'doughnut', 'bar'].includes(w.chartType) ? w.chartType : 'bar';
        kind = 'distribution';
    }

    return normalizeWidget({
        engine: WIDGET_ENGINE,
        presetId: '',
        title: w.title || t('common.untitled'),
        projectId: w.projectId || projectId || '',
        metric: {
            id: 'main',
            unit,
            kind,
            chart,
            query,
            description: '',
            note: w.formula ? t('legacy.migratedNote', { formula: w.formula }) : ''
        },
        widthSpan: w.widthSpan,
        heightSpan: w.heightSpan,
        colorPalette: w.colorPalette,
        showLegend: w.showLegend,
        showGridlines: w.showGridlines,
        xAxisLabel: w.xAxisLabel,
        yAxisLabel: w.yAxisLabel
    }, projectId || '');
}

// ---------------------------------------------------------------------------
// Widget editor
// ---------------------------------------------------------------------------

export async function configureWidgetModal({
    widgetData = null,
    editingIndex = null,
    projectsList = [],
    defaultProjectId = '',
    widgets = [],
    renderAllWidgets = async () => {},
    catalog = null
}) {
    const hasWidgetData = widgetData !== null && widgetData !== undefined && typeof widgetData === 'object';
    const editing = editingIndex !== null && editingIndex !== undefined;
    const fallbackProject = defaultProjectId
        || (projectsList[0] && projectsList[0].id)
        || '';

    let draft = hasWidgetData
        ? normalizeWidget(JSON.parse(JSON.stringify(widgetData)), fallbackProject)
        : createWidgetFromPreset('events_over_time', fallbackProject);
    if (!draft) draft = createWidgetFromPreset('events_over_time', fallbackProject);

    let isLegacy = draft.engine === 'legacy';
    const isCatalog = draft.engine === CATALOG_ENGINE;
    let selectorSeq = 0;
    let selectorTargets = {};

    const content = openModal(`<div class="wm-shell" id="wm-editor-shell"></div>`, true);
    if (!content) return;

    const shell = content.querySelector('#wm-editor-shell');

    const getQuery = () => draft.metric.query;

    const bindSelectorBlocks = (root) => {
        root.querySelectorAll('[data-selector-id]').forEach(block => {
            const id = block.dataset.selectorId;
            const target = selectorTargets[id];
            if (!target) return;
            if (!Array.isArray(target.events) || target.events.length === 0) target.events = ['*'];
            if (!Array.isArray(target.conditions)) target.conditions = [];

            const eventsInput = block.querySelector('.wm-sel-events');
            eventsInput.oninput = () => {
                target.events = parseEvents(eventsInput.value);
            };

            const kindSelect = block.querySelector('.wm-sel-kind');
            kindSelect.onchange = () => {
                if (kindSelect.value) target.event_kind = kindSelect.value;
                else delete target.event_kind;
            };

            block.querySelectorAll('.wm-cond-row').forEach(row => {
                const index = Number(row.dataset.index);
                const cond = target.conditions[index];
                if (!cond) return;
                const fieldSelect = row.querySelector('.wm-cond-field');
                const customInput = row.querySelector('.wm-cond-custom');
                const opSelect = row.querySelector('.wm-cond-op');
                const valueInput = row.querySelector('.wm-cond-value');
                const removeBtn = row.querySelector('.wm-cond-remove');

                const applyField = () => {
                    if (fieldSelect.value === '__prop__') {
                        const key = customInput ? customInput.value.trim() : '';
                        cond.field = `prop:${key}`;
                    } else {
                        cond.field = fieldSelect.value;
                    }
                };
                fieldSelect.onchange = () => {
                    if (customInput) customInput.style.display = fieldSelect.value === '__prop__' ? '' : 'none';
                    applyField();
                };
                if (customInput) {
                    customInput.oninput = applyField;
                }
                opSelect.onchange = () => {
                    cond.op = opSelect.value;
                    if (valueInput) {
                        valueInput.style.display = ['exists', 'not_exists'].includes(cond.op) ? 'none' : '';
                    }
                };
                if (valueInput) {
                    valueInput.oninput = () => {
                        cond.value = valueInput.value;
                    };
                }
                removeBtn.onclick = () => {
                    target.conditions.splice(index, 1);
                    renderQueryFields();
                };
            });

            const addBtn = block.querySelector('.wm-cond-add');
            if (addBtn) {
                addBtn.onclick = () => {
                    target.conditions = Array.isArray(target.conditions) ? target.conditions : [];
                    target.conditions.push({ field: 'name', op: 'eq', value: '' });
                    renderQueryFields();
                };
            }
        });
    };

    function selectorHtml(target, title, hint = '') {
        const lang = getLang();
        if (!target || typeof target !== 'object') target = { events: ['*'] };
        if (!Array.isArray(target.events) || target.events.length === 0) target.events = ['*'];
        if (!Array.isArray(target.conditions)) target.conditions = [];
        const id = `s${selectorSeq++}`;
        selectorTargets[id] = target;

        const conditionsHtml = target.conditions.map((cond, index) => {
            const field = cond.field || 'name';
            const isProp = field.startsWith('prop:');
            const customKey = isProp ? field.slice(5) : '';
            const fieldValue = isProp ? '__prop__' : field;
            const op = cond.op || 'eq';
            const hideValue = ['exists', 'not_exists'].includes(op);
            return `<div class="wm-cond-row" data-index="${index}">
                <select class="search-input wm-cond-field">
                    ${optionsHtml(localizeConditionFields(CONDITION_FIELDS, getLang()), fieldValue)}
                </select>
                <input class="search-input wm-cond-custom" type="text" placeholder="${escapeAttr(t('sel.propertyKey'))}" value="${escapeAttr(customKey)}" style="display:${isProp ? '' : 'none'};">
                <select class="search-input wm-cond-op">
                    ${optionsHtml(localizeConditionOps(CONDITION_OPS, getLang()), op)}
                </select>
                <input class="search-input wm-cond-value" type="text" placeholder="${escapeAttr(t('sel.value'))}" value="${escapeAttr(cond.value === undefined ? '' : cond.value)}" style="display:${hideValue ? 'none' : ''};">
                <button type="button" class="btn btn-sm btn-danger wm-cond-remove" title="${escapeAttr(t('sel.removeCondition'))}">✕</button>
            </div>`;
        }).join('');

        return `<div class="wm-selector" data-selector-id="${escapeAttr(id)}">
            <div class="wm-selector-head"><span class="wm-label">${escapeHtml(title)}</span>${hint ? `<span class="wm-hint">${escapeHtml(hint)}</span>` : ''}</div>
            <div class="wm-selector-main">
                <input class="search-input wm-sel-events" type="text" placeholder="${escapeAttr(t('sel.eventsPlaceholder'))}" value="${escapeAttr((target.events || ['*']).join(', '))}">
                <select class="search-input wm-sel-kind">
                    <option value=""${!target.event_kind ? ' selected' : ''}>${escapeHtml(t('sel.bothSources'))}</option>
                    <option value="posthog"${target.event_kind === 'posthog' ? ' selected' : ''}>${escapeHtml(t('sel.posthog'))}</option>
                    <option value="sentry"${target.event_kind === 'sentry' ? ' selected' : ''}>${escapeHtml(t('sel.sentry'))}</option>
                </select>
            </div>
            ${conditionsHtml ? `<div class="wm-conditions">${conditionsHtml}</div>` : ''}
            <button type="button" class="btn btn-sm wm-cond-add">${escapeHtml(t('sel.addCondition'))}</button>
        </div>`;
    }

    function listRow(label, inner) {
        return `<div class="wm-list-row">${label}${inner}</div>`;
    }

    function buildQueryHtml(type) {
        const q = getQuery();
        selectorTargets = {};
        selectorSeq = 0;

        switch (type) {
            case 'funnel': {
                if (!Array.isArray(q.steps)) q.steps = defaultQueryFor(type).steps;
                const rows = q.steps.map((step, index) => `
                    <div class="wm-list-row wm-step-row" data-index="${index}">
                        <div class="wm-step-head">
                            <span class="wm-step-num">${index + 1}</span>
                            <input class="search-input wm-step-label" type="text" placeholder="${escapeAttr(t('q.stepLabel'))}" value="${escapeAttr(step.label || '')}">
                            <button type="button" class="btn btn-sm btn-danger wm-step-remove" title="${escapeAttr(t('q.removeStep'))}">✕</button>
                        </div>
                        ${selectorHtml(step, t('sel.events'), '')}
                    </div>
                `).join('');
                return `<div class="wm-list">${rows}</div>
                    <button type="button" class="btn btn-sm" id="wm-add-step">${escapeHtml(t('q.addStep'))}</button>`;
            }
            case 'retention':
                return `
                    ${selectorHtml(q, t('sel.cohortEvents'), t('sel.cohortHint'))}
                    <div class="wm-grid-2">
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.retentionDays'))}</label>
                            <input class="search-input" id="wm-q-days" type="text" placeholder="1, 7, 30" value="${escapeAttr((q.days || [1, 7, 30]).join(', '))}">
                            <span class="wm-hint">${escapeHtml(t('q.retentionHint'))}</span>
                        </div>
                    </div>`;
            case 'latest_distribution':
            case 'distribution': {
                if (!q.dimension) q.dimension = type === 'distribution' ? 'name' : 'os';
                const lang = getLang();
                const dims = localizeDimensions(DIMENSIONS, lang);
                const knownDim = dims.some(d => d.id === q.dimension && d.id !== '__custom__');
                const dimValue = knownDim ? q.dimension : '__custom__';
                const customDim = knownDim ? '' : q.dimension;
                const distExtras = type === 'distribution'
                    ? `<label class="wm-check"><input type="checkbox" id="wm-q-unique"${q.unique_users ? ' checked' : ''}> ${escapeHtml(t('q.countUnique'))}</label>
                       <label class="wm-check"><input type="checkbox" id="wm-q-firstline"${q.group_first_line ? ' checked' : ''}> ${escapeHtml(t('q.groupFirstLine'))}</label>`
                    : `<label class="wm-check"><input type="checkbox" id="wm-q-unknown"${q.unknown_label ? ' checked' : ''}> ${escapeHtml(t('q.labelUnknown'))}</label>`;
                return `
                    ${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-grid-2">
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.groupBy'))}</label>
                            <select class="search-input" id="wm-q-dimension">${optionsHtml(localizeDimensions(DIMENSIONS, getLang()), dimValue)}</select>
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.customDimension'))}</label>
                            <input class="search-input" id="wm-q-dimension-custom" type="text" placeholder="${escapeAttr(t('q.customDimensionPlaceholder'))}" value="${escapeAttr(customDim)}" style="display:${dimValue === '__custom__' ? '' : 'none'};">
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.limitRows'))}</label>
                            <input class="search-input" id="wm-q-limit" type="number" min="1" max="100" value="${escapeAttr(q.limit || (type === 'distribution' ? 10 : 8))}">
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.valueFormat'))}</label>
                            <select class="search-input" id="wm-q-format">
                                <option value=""${!q.format ? ' selected' : ''}>${escapeHtml(t('q.defaultNumbers'))}</option>
                                <option value="bytes"${q.format === 'bytes' ? ' selected' : ''}>${escapeHtml(t('q.bytes'))}</option>
                            </select>
                        </div>
                    </div>
                    <div class="wm-checks">
                        <label class="wm-check"><input type="checkbox" id="wm-q-exclude-empty"${q.exclude_empty ? ' checked' : ''}> ${escapeHtml(t('q.excludeEmpty'))}</label>
                        ${distExtras}
                    </div>`;
            }
            case 'stats':
                return `
                    ${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-grid-2">
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.numericProperty'))}</label>
                            <input class="search-input" id="wm-q-field" type="text" placeholder="e.g. duration_ms" value="${escapeAttr(q.field || '')}">
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.percentiles'))}</label>
                            <input class="search-input" id="wm-q-percentiles" type="text" placeholder="50, 95" value="${escapeAttr((q.percentiles || [50, 95]).join(', '))}">
                        </div>
                    </div>`;
            case 'error_free_users':
                q.active = q.active || selector();
                q.errors = q.errors || { events: ['*'], event_kind: 'sentry' };
                return `
                    ${selectorHtml(q.active, t('sel.activeUsers'), t('sel.activeHint'))}
                    ${selectorHtml(q.errors, t('sel.errorEvents'), t('sel.errorHint'))}`;
            case 'ratio_series':
                q.numerator = q.numerator || selector();
                q.denominator = q.denominator || selector();
                return `
                    <div class="wm-field">
                        <label class="wm-label">${escapeHtml(t('q.seriesLabel'))}</label>
                        <input class="search-input" id="wm-q-label" type="text" value="${escapeAttr(q.label || 'Ratio')}">
                    </div>
                    ${selectorHtml(q.numerator, t('sel.numeratorEvents'), '')}
                    ${selectorHtml(q.denominator, t('sel.denominatorEvents'), '')}`;
            case 'paired_outcomes':
                q.start = q.start || selector();
                q.end = q.end || selector();
                return `
                    ${selectorHtml(q.start, t('sel.startEvents'), '')}
                    ${selectorHtml(q.end, t('sel.endEvents'), '')}
                    <div class="wm-grid-2">
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.outcomeProperty'))} <span class="wm-hint">${escapeHtml(t('meta.optional'))}</span></label>
                            <input class="search-input" id="wm-q-field" type="text" placeholder="e.g. success" value="${escapeAttr(q.outcome_field || '')}">
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.successValue'))}</label>
                            <input class="search-input" id="wm-q-success" type="text" placeholder="true / 1" value="${escapeAttr(q.success_value === undefined ? '' : q.success_value)}">
                        </div>
                    </div>`;
            case 'cumulative_delta': {
                if (!Array.isArray(q.counters) || q.counters.length === 0) q.counters = [{ label: 'Count', field: 'value' }];
                const rows = q.counters.map((counter, index) => `
                    <div class="wm-list-row wm-counter-row" data-index="${index}">
                        <input class="search-input wm-counter-label" type="text" placeholder="${escapeAttr(t('q.label'))}" value="${escapeAttr(counter.label || '')}">
                        <input class="search-input wm-counter-field" type="text" placeholder="${escapeAttr(t('q.propertyField'))}" value="${escapeAttr(counter.field || '')}">
                        <button type="button" class="btn btn-sm btn-danger wm-counter-remove" title="${escapeAttr(t('q.remove'))}">✕</button>
                    </div>
                `).join('');
                return `${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-list">${rows}</div>
                    <button type="button" class="btn btn-sm" id="wm-add-counter">${escapeHtml(t('q.addCounter'))}</button>`;
            }
            case 'sum_series':
                return `
                    ${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-field">
                        <label class="wm-label">${escapeHtml(t('q.numericProperties'))}</label>
                        <input class="search-input" id="wm-q-fields" type="text" placeholder="duration_ms, size_bytes" value="${escapeAttr((q.fields || []).join(', '))}">
                        <span class="wm-hint">${escapeHtml(t('q.commaHint'))}</span>
                    </div>`;
            case 'sum_rows': {
                if (!Array.isArray(q.rows) || q.rows.length === 0) q.rows = defaultQueryFor(type).rows;
                const rows = q.rows.map((row, index) => `
                    <div class="wm-list-row wm-row" data-index="${index}">
                        <input class="search-input wm-row-label" type="text" placeholder="${escapeAttr(t('q.rowLabel'))}" value="${escapeAttr(row.label || '')}">
                        <input class="search-input wm-row-fields" type="text" placeholder="${escapeAttr(t('q.rowFields'))}" value="${escapeAttr((row.fields || []).join(', '))}">
                        <button type="button" class="btn btn-sm btn-danger wm-row-remove" title="${escapeAttr(t('q.remove'))}">✕</button>
                    </div>
                `).join('');
                return `${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-list">${rows}</div>
                    <button type="button" class="btn btn-sm" id="wm-add-row">${escapeHtml(t('q.addRow'))}</button>`;
            }
            case 'percent_of_sum':
                return `
                    ${selectorHtml(q, t('sel.sourceEvents'), '')}
                    <div class="wm-grid-2">
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.numProperties'))}</label>
                            <input class="search-input" id="wm-q-num-fields" type="text" placeholder="a, b" value="${escapeAttr((q.numerator_fields || []).join(', '))}">
                        </div>
                        <div class="wm-field">
                            <label class="wm-label">${escapeHtml(t('q.denProperties'))}</label>
                            <input class="search-input" id="wm-q-den-fields" type="text" placeholder="total" value="${escapeAttr((q.denominator_fields || []).join(', '))}">
                        </div>
                    </div>`;
            case 'count_series': {
                const series = Array.isArray(q.series) ? q.series : [];
                const rows = series.map((item, index) => `
                    <div class="wm-list-row wm-series-row" data-index="${index}">
                        <div class="wm-step-head">
                            <input class="search-input wm-series-label" type="text" placeholder="${escapeAttr(t('q.seriesLabel'))}" value="${escapeAttr(item.label || '')}">
                            <button type="button" class="btn btn-sm btn-danger wm-series-remove" title="${escapeAttr(t('q.removeSeries'))}">✕</button>
                        </div>
                        ${selectorHtml(item, t('sel.events'), '')}
                    </div>
                `).join('');
                return `
                    ${selectorHtml(q, t('sel.primaryEvents'), '')}
                    ${rows ? `<div class="wm-list">${rows}</div>` : ''}
                    <button type="button" class="btn btn-sm" id="wm-add-series">${escapeHtml(t('q.addSeries'))}</button>`;
            }
            default:
                return selectorHtml(q, t('sel.sourceEvents'), '');
        }
    }

    function renderQueryFields() {
        const qc = shell.querySelector('#wm-query-fields');
        if (!qc) return;
        const query = getQuery();
        qc.innerHTML = buildQueryHtml(query.type);
        bindSelectorBlocks(qc);

        // Bind type-specific inputs.
        const bind = (selector, eventName, handler) => {
            qc.querySelectorAll(selector).forEach(el => {
                el[eventName] = handler(el);
            });
        };

        const q = getQuery();
        const type = q.type;

        if (type === 'funnel') {
            qc.querySelectorAll('.wm-step-row').forEach(row => {
                const index = Number(row.dataset.index);
                const step = q.steps[index];
                if (!step) return;
                const labelInput = row.querySelector('.wm-step-label');
                if (labelInput) labelInput.oninput = () => { step.label = labelInput.value; };
                const removeBtn = row.querySelector('.wm-step-remove');
                if (removeBtn) removeBtn.onclick = () => {
                    if (q.steps.length <= 2) return;
                    q.steps.splice(index, 1);
                    renderQueryFields();
                };
            });
            const addStep = qc.querySelector('#wm-add-step');
            if (addStep) addStep.onclick = () => {
                q.steps = Array.isArray(q.steps) ? q.steps : [];
                q.steps.push({ label: t('q.stepN', { n: q.steps.length + 1 }), events: ['*'] });
                renderQueryFields();
            };
        } else if (type === 'retention') {
            const days = qc.querySelector('#wm-q-days');
            if (days) days.oninput = () => {
                q.days = parseNumberList(days.value, q.days || [1, 7, 30]).filter(n => n > 0).map(n => Math.trunc(n));
            };
        } else if (type === 'distribution' || type === 'latest_distribution') {
            const dimSelect = qc.querySelector('#wm-q-dimension');
            const dimCustom = qc.querySelector('#wm-q-dimension-custom');
            if (dimSelect && dimCustom) {
                dimSelect.onchange = () => {
                    if (dimSelect.value === '__custom__') {
                        dimCustom.style.display = '';
                        q.dimension = dimCustom.value.trim() || 'prop:';
                    } else {
                        dimCustom.style.display = 'none';
                        q.dimension = dimSelect.value;
                    }
                };
                dimCustom.oninput = () => {
                    q.dimension = dimCustom.value.trim() || 'prop:';
                };
            }
            const limit = qc.querySelector('#wm-q-limit');
            if (limit) limit.oninput = () => { q.limit = Math.max(1, Math.min(100, Number(limit.value) || 10)); };
            const format = qc.querySelector('#wm-q-format');
            if (format) format.onchange = () => {
                if (format.value) q.format = format.value; else delete q.format;
            };
            const exclude = qc.querySelector('#wm-q-exclude-empty');
            if (exclude) exclude.onchange = () => { q.exclude_empty = exclude.checked; };
            const unique = qc.querySelector('#wm-q-unique');
            if (unique) unique.onchange = () => { q.unique_users = unique.checked; };
            const firstLine = qc.querySelector('#wm-q-firstline');
            if (firstLine) firstLine.onchange = () => { q.group_first_line = firstLine.checked; };
            const unknown = qc.querySelector('#wm-q-unknown');
            if (unknown) unknown.onchange = () => { q.unknown_label = unknown.checked; };
        } else if (type === 'stats') {
            const field = qc.querySelector('#wm-q-field');
            if (field) field.oninput = () => {
                const val = field.value.trim();
                if (val) q.field = val; else delete q.field;
            };
            const percents = qc.querySelector('#wm-q-percentiles');
            if (percents) percents.oninput = () => {
                q.percentiles = parseNumberList(percents.value, [50, 95]).map(n => Math.max(1, Math.min(99, n)));
            };
        } else if (type === 'ratio_series') {
            const label = qc.querySelector('#wm-q-label');
            if (label) label.oninput = () => { q.label = label.value; };
        } else if (type === 'paired_outcomes') {
            const field = qc.querySelector('#wm-q-field');
            if (field) field.oninput = () => {
                const val = field.value.trim();
                if (val) q.outcome_field = val; else delete q.outcome_field;
            };
            const success = qc.querySelector('#wm-q-success');
            if (success) success.oninput = () => {
                const val = success.value.trim();
                if (val) q.success_value = val; else delete q.success_value;
            };
        } else if (type === 'cumulative_delta') {
            qc.querySelectorAll('.wm-counter-row').forEach(row => {
                const index = Number(row.dataset.index);
                const counter = q.counters[index];
                if (!counter) return;
                const label = row.querySelector('.wm-counter-label');
                const field = row.querySelector('.wm-counter-field');
                const remove = row.querySelector('.wm-counter-remove');
                if (label) label.oninput = () => { counter.label = label.value; };
                if (field) field.oninput = () => { counter.field = field.value; };
                if (remove) remove.onclick = () => {
                    q.counters.splice(index, 1);
                    renderQueryFields();
                };
            });
            const add = qc.querySelector('#wm-add-counter');
            if (add) add.onclick = () => {
                q.counters = Array.isArray(q.counters) ? q.counters : [];
                q.counters.push({ label: t('q.counterN', { n: q.counters.length + 1 }), field: '' });
                renderQueryFields();
            };
        } else if (type === 'sum_series') {
            const fields = qc.querySelector('#wm-q-fields');
            if (fields) fields.oninput = () => { q.fields = parseStringList(fields.value); };
        } else if (type === 'sum_rows') {
            qc.querySelectorAll('.wm-list-row').forEach(row => {
                const index = Number(row.dataset.index);
                const item = q.rows[index];
                if (!item) return;
                const label = row.querySelector('.wm-row-label');
                const fields = row.querySelector('.wm-row-fields');
                const remove = row.querySelector('.wm-row-remove');
                if (label) label.oninput = () => { item.label = label.value; };
                if (fields) fields.oninput = () => { item.fields = parseStringList(fields.value); };
                if (remove) remove.onclick = () => {
                    q.rows.splice(index, 1);
                    renderQueryFields();
                };
            });
            const add = qc.querySelector('#wm-add-row');
            if (add) add.onclick = () => {
                q.rows = Array.isArray(q.rows) ? q.rows : [];
                q.rows.push({ label: t('q.rowN', { n: q.rows.length + 1 }), fields: [] });
                renderQueryFields();
            };
        } else if (type === 'percent_of_sum') {
            const num = qc.querySelector('#wm-q-num-fields');
            const den = qc.querySelector('#wm-q-den-fields');
            if (num) num.oninput = () => { q.numerator_fields = parseStringList(num.value); };
            if (den) den.oninput = () => { q.denominator_fields = parseStringList(den.value); };
        } else if (type === 'count_series') {
            qc.querySelectorAll('.wm-series-row').forEach(row => {
                const index = Number(row.dataset.index);
                const item = q.series[index];
                if (!item) return;
                const label = row.querySelector('.wm-series-label');
                const remove = row.querySelector('.wm-series-remove');
                if (label) label.oninput = () => { item.label = label.value; };
                if (remove) remove.onclick = () => {
                    q.series.splice(index, 1);
                    renderQueryFields();
                };
            });
            const add = qc.querySelector('#wm-add-series');
            if (add) add.onclick = () => {
                q.series = Array.isArray(q.series) ? q.series : [];
                q.series.push({ label: t('q.seriesN', { n: q.series.length + 1 }), events: ['*'] });
                renderQueryFields();
            };
        }
    }

    function renderMetaFields() {
        const container = shell.querySelector('#wm-meta-fields');
        if (!container) return;

        container.innerHTML = `
            <div class="wm-grid-2">
                <div class="wm-field">
                    <label class="wm-label" for="wm-title">${escapeHtml(t('meta.title'))}</label>
                    <input class="search-input" id="wm-title" type="text" value="${escapeAttr(draft.title || '')}" placeholder="${escapeAttr(t('meta.titlePlaceholder'))}">
                </div>
                <div class="wm-field">
                    <label class="wm-label" for="wm-project">${escapeHtml(t('meta.project'))}</label>
                    <select class="search-input" id="wm-project">
                        ${optionsHtml(projectsList.map(p => ({ id: p.id, name: p.name || p.id })), draft.projectId)}
                    </select>
                </div>
                <div class="wm-field">
                    <label class="wm-label" for="wm-unit">${escapeHtml(t('meta.unit'))}</label>
                    <select class="search-input" id="wm-unit">${optionsHtml(localizeUnits(UNITS), draft.metric.unit)}</select>
                </div>
                <div class="wm-field">
                    <label class="wm-label" for="wm-chart">${escapeHtml(t('meta.chart'))}</label>
                    <select class="search-input" id="wm-chart"></select>
                </div>
            </div>
            <div class="wm-grid-2">
                <div class="wm-field">
                    <label class="wm-label" for="wm-description">${escapeHtml(t('meta.description'))} <span class="wm-hint">${escapeHtml(t('meta.descriptionHint'))}</span></label>
                    <input class="search-input" id="wm-description" type="text" value="${escapeAttr(draft.metric.description || '')}" placeholder="${escapeAttr(t('meta.descriptionPlaceholder'))}">
                </div>
                <div class="wm-field">
                    <label class="wm-label" for="wm-note">${escapeHtml(t('meta.note'))}</label>
                    <input class="search-input" id="wm-note" type="text" value="${escapeAttr(draft.metric.note || '')}" placeholder="${escapeAttr(t('meta.notePlaceholder'))}">
                </div>
            </div>
            <div class="wm-grid-2">
                <div class="wm-field">
                    <label class="wm-label">${escapeHtml(t('meta.width'))}</label>
                    <select class="search-input" id="wm-width">
                        <option value="1"${draft.widthSpan === '1' ? ' selected' : ''}>${escapeHtml(t('meta.width1'))}</option>
                        <option value="2"${draft.widthSpan === '2' ? ' selected' : ''}>${escapeHtml(t('meta.width2'))}</option>
                        <option value="3"${draft.widthSpan === '3' ? ' selected' : ''}>${escapeHtml(t('meta.width3'))}</option>
                        <option value="4"${draft.widthSpan === '4' ? ' selected' : ''}>${escapeHtml(t('meta.width4'))}</option>
                    </select>
                </div>
                <div class="wm-field">
                    <label class="wm-label">${escapeHtml(t('meta.height'))}</label>
                    <select class="search-input" id="wm-height">
                        <option value="small"${draft.heightSpan === 'small' ? ' selected' : ''}>${escapeHtml(t('meta.heightSmall'))}</option>
                        <option value="medium"${draft.heightSpan === 'medium' ? ' selected' : ''}>${escapeHtml(t('meta.heightMedium'))}</option>
                        <option value="large"${draft.heightSpan === 'large' ? ' selected' : ''}>${escapeHtml(t('meta.heightLarge'))}</option>
                    </select>
                </div>
            </div>
            <div class="wm-grid-2">
                <div class="wm-field">
                    <label class="wm-label" for="wm-xaxis">${escapeHtml(t('meta.xAxis'))}</label>
                    <input class="search-input" id="wm-xaxis" type="text" value="${escapeAttr(draft.xAxisLabel || '')}" placeholder="${escapeAttr(t('meta.optional'))}">
                </div>
                <div class="wm-field">
                    <label class="wm-label" for="wm-yaxis">${escapeHtml(t('meta.yAxis'))}</label>
                    <input class="search-input" id="wm-yaxis" type="text" value="${escapeAttr(draft.yAxisLabel || '')}" placeholder="${escapeAttr(t('meta.optional'))}">
                </div>
            </div>
            <div class="wm-field">
                <label class="wm-label">${escapeHtml(t('meta.palette'))}</label>
                <div class="wm-palettes" id="wm-palettes">
                    ${PALETTES.map(p => {
                        const pName = paletteLabel(p);
                        return `
                        <button type="button" class="wm-palette${draft.colorPalette === p.id ? ' active' : ''}" data-palette="${escapeAttr(p.id)}" title="${escapeAttr(pName)}">
                            <span class="wm-palette-swatches">
                                ${p.colors.slice(0, 4).map(c => `<i style="background:${escapeAttr(c)}"></i>`).join('')}
                            </span>
                            <span>${escapeHtml(pName)}</span>
                        </button>`;
                    }).join('')}
                </div>
            </div>
            <div class="wm-checks">
                <label class="wm-check"><input type="checkbox" id="wm-legend"${draft.showLegend ? ' checked' : ''}> ${escapeHtml(t('meta.showLegend'))}</label>
                <label class="wm-check"><input type="checkbox" id="wm-grid"${draft.showGridlines ? ' checked' : ''}> ${escapeHtml(t('meta.showGridlines'))}</label>
            </div>
        `;

        const chartSelect = container.querySelector('#wm-chart');
        const updateChartOptions = (type, selected) => {
            const allowed = allowedChartsForQuery(type);
            chartSelect.innerHTML = allowed.map(c => `<option value="${escapeAttr(c)}"${c === selected ? ' selected' : ''}>${escapeHtml(chartLabel(c))}</option>`).join('');
        };

        updateChartOptions(getQuery().type, draft.metric.chart);
        if (!chartSelect.options.length) updateChartOptions(getQuery().type, '');

        shell.querySelector('#wm-title').oninput = (e) => { draft.title = e.target.value; };
        shell.querySelector('#wm-project').onchange = (e) => { draft.projectId = e.target.value; };
        shell.querySelector('#wm-unit').onchange = (e) => { draft.metric.unit = e.target.value; };
        chartSelect.onchange = () => { draft.metric.chart = chartSelect.value; };
        shell.querySelector('#wm-description').oninput = (e) => { draft.metric.description = e.target.value; };
        shell.querySelector('#wm-note').oninput = (e) => { draft.metric.note = e.target.value; };
        shell.querySelector('#wm-width').onchange = (e) => { draft.widthSpan = e.target.value; };
        shell.querySelector('#wm-height').onchange = (e) => { draft.heightSpan = e.target.value; };
        shell.querySelector('#wm-xaxis').oninput = (e) => { draft.xAxisLabel = e.target.value; };
        shell.querySelector('#wm-yaxis').oninput = (e) => { draft.yAxisLabel = e.target.value; };
        shell.querySelector('#wm-legend').onchange = (e) => { draft.showLegend = e.target.checked; };
        shell.querySelector('#wm-grid').onchange = (e) => { draft.showGridlines = e.target.checked; };

        shell.querySelectorAll('.wm-palette').forEach(btn => {
            btn.onclick = () => {
                draft.colorPalette = btn.dataset.palette;
                shell.querySelectorAll('.wm-palette').forEach(b => b.classList.toggle('active', b === btn));
            };
        });
    }

    function catalogMetricInfo() {
        if (!catalog || !Array.isArray(catalog.metrics)) return null;
        return catalog.metrics.find(m => m && m.id === draft.metricId) || null;
    }

    function renderCatalogEditor() {
        const lang = getLang();
        const info = catalogMetricInfo();
        const allowed = allowedChartsForKind(draft.kind || (info && info.kind) || '');
        const chartValue = allowed.includes(draft.chart) ? draft.chart : (allowed[0] || draft.chart || '');
        if (chartValue) draft.chart = chartValue;
        const infoHtml = info
            ? `
                <div class="wm-notice wm-catalog-info">
                    <div>
                        <strong>${escapeHtml(info.title || info.id)}</strong>
                        ${info.description ? `<div>${escapeHtml(info.description)}</div>` : ''}
                        ${info.formula ? `<div class="wm-hint">${escapeHtml(t('widget.formulaPrefix', { formula: info.formula }, lang))}</div>` : ''}
                    </div>
                </div>
            `
            : `<div class="wm-notice"><div>${escapeHtml(t('meta.catalogInfoMissing', {}, lang))}</div></div>`;

        shell.innerHTML = `
            <div class="modal-header">
                <div>
                    <h2>${escapeHtml(editing ? t('modal.editWidget', {}, lang) : t('modal.newWidget', {}, lang))}</h2>
                    <p class="wm-subtitle">${escapeHtml(t('modal.catalogSubtitle', {}, lang))}</p>
                </div>
                <button class="wm-close" id="wm-close" type="button" aria-label="${escapeAttr(t('common.close', {}, lang))}">✕</button>
            </div>
            <div class="wm-body">
                ${infoHtml}
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-title">${escapeHtml(t('meta.title', {}, lang))}</label>
                        <input class="search-input" id="wm-title" type="text" value="${escapeAttr(draft.title || '')}" placeholder="${escapeAttr(t('meta.titlePlaceholder', {}, lang))}">
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-project">${escapeHtml(t('meta.project', {}, lang))}</label>
                        <select class="search-input" id="wm-project">
                            ${optionsHtml(projectsList.map(p => ({ id: p.id, name: p.name || p.id })), draft.projectId)}
                        </select>
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-chart">${escapeHtml(t('meta.chart', {}, lang))}</label>
                        <select class="search-input" id="wm-chart">
                            ${allowed.map(c => `<option value="${escapeAttr(c)}"${c === chartValue ? ' selected' : ''}>${escapeHtml(chartLabel(c, lang))}</option>`).join('')}
                        </select>
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-note">${escapeHtml(t('meta.note', {}, lang))}</label>
                        <input class="search-input" id="wm-note" type="text" value="${escapeAttr(draft.note || '')}" placeholder="${escapeAttr(t('meta.notePlaceholder', {}, lang))}">
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label">${escapeHtml(t('meta.width', {}, lang))}</label>
                        <select class="search-input" id="wm-width">
                            <option value="1"${draft.widthSpan === '1' ? ' selected' : ''}>${escapeHtml(t('meta.width1', {}, lang))}</option>
                            <option value="2"${draft.widthSpan === '2' ? ' selected' : ''}>${escapeHtml(t('meta.width2', {}, lang))}</option>
                            <option value="3"${draft.widthSpan === '3' ? ' selected' : ''}>${escapeHtml(t('meta.width3', {}, lang))}</option>
                            <option value="4"${draft.widthSpan === '4' ? ' selected' : ''}>${escapeHtml(t('meta.width4', {}, lang))}</option>
                        </select>
                    </div>
                    <div class="wm-field">
                        <label class="wm-label">${escapeHtml(t('meta.height', {}, lang))}</label>
                        <select class="search-input" id="wm-height">
                            <option value="small"${draft.heightSpan === 'small' ? ' selected' : ''}>${escapeHtml(t('meta.heightSmall', {}, lang))}</option>
                            <option value="medium"${draft.heightSpan === 'medium' ? ' selected' : ''}>${escapeHtml(t('meta.heightMedium', {}, lang))}</option>
                            <option value="large"${draft.heightSpan === 'large' ? ' selected' : ''}>${escapeHtml(t('meta.heightLarge', {}, lang))}</option>
                        </select>
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-xaxis">${escapeHtml(t('meta.xAxis', {}, lang))}</label>
                        <input class="search-input" id="wm-xaxis" type="text" value="${escapeAttr(draft.xAxisLabel || '')}" placeholder="${escapeAttr(t('meta.optional', {}, lang))}">
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-yaxis">${escapeHtml(t('meta.yAxis', {}, lang))}</label>
                        <input class="search-input" id="wm-yaxis" type="text" value="${escapeAttr(draft.yAxisLabel || '')}" placeholder="${escapeAttr(t('meta.optional', {}, lang))}">
                    </div>
                </div>
                <div class="wm-field">
                    <label class="wm-label">${escapeHtml(t('meta.palette', {}, lang))}</label>
                    <div class="wm-palettes" id="wm-palettes">
                        ${PALETTES.map(p => {
                            const pName = paletteLabel(p, lang);
                            return `
                            <button type="button" class="wm-palette${draft.colorPalette === p.id ? ' active' : ''}" data-palette="${escapeAttr(p.id)}" title="${escapeAttr(pName)}">
                                <span class="wm-palette-swatches">
                                    ${p.colors.slice(0, 4).map(c => `<i style="background:${escapeAttr(c)}"></i>`).join('')}
                                </span>
                                <span>${escapeHtml(pName)}</span>
                            </button>`;
                        }).join('')}
                    </div>
                </div>
                <div class="wm-checks">
                    <label class="wm-check"><input type="checkbox" id="wm-legend"${draft.showLegend ? ' checked' : ''}> ${escapeHtml(t('meta.showLegend', {}, lang))}</label>
                    <label class="wm-check"><input type="checkbox" id="wm-grid"${draft.showGridlines ? ' checked' : ''}> ${escapeHtml(t('meta.showGridlines', {}, lang))}</label>
                </div>
                <div class="wm-error" id="wm-error" role="alert" style="display:none;"></div>
            </div>
            <div class="wm-footer">
                <button class="btn" id="wm-cancel" type="button">${escapeHtml(t('common.cancel', {}, lang))}</button>
                <button class="btn btn-primary" id="wm-save" type="button">${escapeHtml(editing ? t('modal.saveWidget', {}, lang) : t('modal.addWidget', {}, lang))}</button>
            </div>
        `;

        shell.querySelector('#wm-title').oninput = (e) => { draft.title = e.target.value; };
        shell.querySelector('#wm-project').onchange = (e) => { draft.projectId = e.target.value; };
        shell.querySelector('#wm-chart').onchange = (e) => { draft.chart = e.target.value; };
        shell.querySelector('#wm-note').oninput = (e) => { draft.note = e.target.value; };
        shell.querySelector('#wm-width').onchange = (e) => { draft.widthSpan = e.target.value; };
        shell.querySelector('#wm-height').onchange = (e) => { draft.heightSpan = e.target.value; };
        shell.querySelector('#wm-xaxis').oninput = (e) => { draft.xAxisLabel = e.target.value; };
        shell.querySelector('#wm-yaxis').oninput = (e) => { draft.yAxisLabel = e.target.value; };
        shell.querySelector('#wm-legend').onchange = (e) => { draft.showLegend = e.target.checked; };
        shell.querySelector('#wm-grid').onchange = (e) => { draft.showGridlines = e.target.checked; };

        shell.querySelectorAll('.wm-palette').forEach(btn => {
            btn.onclick = () => {
                draft.colorPalette = btn.dataset.palette;
                shell.querySelectorAll('.wm-palette').forEach(b => b.classList.toggle('active', b === btn));
            };
        });

        shell.querySelector('#wm-close').onclick = closeModal;
        shell.querySelector('#wm-cancel').onclick = closeModal;
        shell.querySelector('#wm-save').onclick = saveWidget;
    }

    function renderEditor() {
        if (isLegacy) {
            renderLegacyEditor();
            return;
        }
        if (isCatalog) {
            renderCatalogEditor();
            return;
        }
        const lang = getLang();
        const type = getQuery().type;
        shell.innerHTML = `
            <div class="modal-header">
                <div>
                    <h2>${escapeHtml(editing ? t('modal.editWidget', {}, lang) : t('modal.newWidget', {}, lang))}</h2>
                    <p class="wm-subtitle">${escapeHtml(t('modal.editorSubtitle', {}, lang))}</p>
                </div>
                <button class="wm-close" id="wm-close" type="button" aria-label="${escapeAttr(t('common.close', {}, lang))}">✕</button>
            </div>
            <div class="wm-body">
                <div id="wm-meta-fields"></div>
                <div class="wm-section">
                    <div class="wm-section-title">${escapeHtml(t('modal.querySection', {}, lang))}</div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-query-type">${escapeHtml(t('modal.queryTypeLabel', {}, lang))}</label>
                        <select class="search-input" id="wm-query-type">
                            ${optionsHtml(localizedQueryTypes(lang), type)}
                        </select>
                    </div>
                    <div id="wm-query-fields"></div>
                </div>
                <div class="wm-error" id="wm-error" role="alert" style="display:none;"></div>
            </div>
            <div class="wm-footer">
                <button class="btn" id="wm-cancel" type="button">${escapeHtml(t('common.cancel', {}, lang))}</button>
                <button class="btn btn-primary" id="wm-save" type="button">${escapeHtml(editing ? t('modal.saveWidget', {}, lang) : t('modal.addWidget', {}, lang))}</button>
            </div>
        `;
        renderMetaFields();

        const typeSelect = shell.querySelector('#wm-query-type');
        typeSelect.onchange = () => {
            const newType = typeSelect.value;
            const defaults = defaultsForType(newType);
            draft.metric.query = defaultQueryFor(newType);
            draft.metric.kind = defaults.kind;
            draft.metric.unit = defaults.unit;
            draft.metric.chart = allowedChartsForQuery(newType).includes(defaults.chart)
                ? defaults.chart
                : allowedChartsForQuery(newType)[0];
            renderMetaFields();
            renderQueryFields();
        };

        renderQueryFields();

        shell.querySelector('#wm-close').onclick = closeModal;
        shell.querySelector('#wm-cancel').onclick = closeModal;
        shell.querySelector('#wm-save').onclick = saveWidget;
    }

    function renderLegacyEditor() {
        const lang = getLang();
        const legacy = draft;
        const chartChoices = ['bar', 'line', 'pie', 'doughnut', 'polarArea', 'radar', 'kpi'];
        shell.innerHTML = `
            <div class="modal-header">
                <div>
                    <h2>${escapeHtml(t('legacy.title', {}, lang))}</h2>
                    <p class="wm-subtitle">${escapeHtml(t('legacy.subtitle', {}, lang))}</p>
                </div>
                <button class="wm-close" id="wm-close" type="button" aria-label="${escapeAttr(t('common.close', {}, lang))}">✕</button>
            </div>
            <div class="wm-body">
                <div class="wm-notice">
                    <div>
                        <strong>${escapeHtml(t('legacy.noticeTitle', {}, lang))}</strong> ${escapeHtml(t('legacy.noticeText', {}, lang))}
                    </div>
                    <button type="button" class="btn btn-sm btn-primary" id="wm-upgrade">${escapeHtml(t('legacy.upgrade', {}, lang))}</button>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-title">${escapeHtml(t('meta.title', {}, lang))}</label>
                        <input class="search-input" id="wm-title" type="text" value="${escapeAttr(legacy.title || '')}">
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-project">${escapeHtml(t('meta.project', {}, lang))}</label>
                        <select class="search-input" id="wm-project">
                            ${optionsHtml(projectsList.map(p => ({ id: p.id, name: p.name || p.id })), legacy.projectId)}
                        </select>
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-table">${escapeHtml(t('legacy.table', {}, lang))}</label>
                        <select class="search-input" id="wm-table">
                            <option value="events"${legacy.table === 'events' ? ' selected' : ''}>${escapeHtml(t('legacy.events', {}, lang))}</option>
                            <option value="sessions"${legacy.table === 'sessions' ? ' selected' : ''}>${escapeHtml(t('legacy.sessions', {}, lang))}</option>
                        </select>
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-metric">${escapeHtml(t('legacy.metric', {}, lang))}</label>
                        <select class="search-input" id="wm-metric">
                            <option value="count"${legacy.metric === 'count' ? ' selected' : ''}>${escapeHtml(t('legacy.eventCount', {}, lang))}</option>
                            <option value="unique_users"${legacy.metric === 'unique_users' ? ' selected' : ''}>${escapeHtml(t('legacy.uniqueUsers', {}, lang))}</option>
                            <option value="errors"${legacy.metric === 'errors' ? ' selected' : ''}>${escapeHtml(t('legacy.errors', {}, lang))}</option>
                        </select>
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-dimension">${escapeHtml(t('legacy.dimension', {}, lang))}</label>
                        <input class="search-input" id="wm-dimension" type="text" value="${escapeAttr(legacy.dimension || 'os')}">
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-formula">${escapeHtml(t('legacy.formula', {}, lang))} <span class="wm-hint">${escapeHtml(t('legacy.formulaHint', {}, lang))}</span></label>
                        <input class="search-input" id="wm-formula" type="text" value="${escapeAttr(legacy.formula || '')}" placeholder="${escapeAttr(t('legacy.formulaPlaceholder', {}, lang))}">
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-legacy-chart">${escapeHtml(t('legacy.chartType', {}, lang))}</label>
                        <select class="search-input" id="wm-legacy-chart">
                            ${optionsHtml(chartChoices.map(c => ({ id: c, name: chartLabel(c, lang) })), legacy.chartType)}
                        </select>
                    </div>
                    <div class="wm-field">
                        <label class="wm-label">${escapeHtml(t('legacy.palette', {}, lang))}</label>
                        <select class="search-input" id="wm-legacy-palette">${optionsHtml(PALETTES.map(p => ({ id: p.id, name: paletteLabel(p, lang) })), legacy.colorPalette)}</select>
                    </div>
                </div>
                <div class="wm-grid-2">
                    <div class="wm-field">
                        <label class="wm-label" for="wm-width">${escapeHtml(t('legacy.width', {}, lang))}</label>
                        <select class="search-input" id="wm-width">
                            ${optionsHtml([{ id: '1', name: t('legacy.columns1', {}, lang) }, { id: '2', name: t('legacy.columns2', {}, lang) }, { id: '3', name: t('legacy.columns3', {}, lang) }, { id: '4', name: t('legacy.columns4', {}, lang) }], legacy.widthSpan)}
                        </select>
                    </div>
                    <div class="wm-field">
                        <label class="wm-label" for="wm-height">${escapeHtml(t('legacy.height', {}, lang))}</label>
                        <select class="search-input" id="wm-height">
                            ${optionsHtml([{ id: 'small', name: t('meta.heightSmall', {}, lang) }, { id: 'medium', name: t('meta.heightMedium', {}, lang) }, { id: 'large', name: t('meta.heightLarge', {}, lang) }], legacy.heightSpan)}
                        </select>
                    </div>
                </div>
                <div class="wm-checks">
                    <label class="wm-check"><input type="checkbox" id="wm-legend"${legacy.showLegend ? ' checked' : ''}> ${escapeHtml(t('meta.showLegend', {}, lang))}</label>
                    <label class="wm-check"><input type="checkbox" id="wm-grid"${legacy.showGridlines ? ' checked' : ''}> ${escapeHtml(t('meta.showGridlines', {}, lang))}</label>
                </div>
                <div class="wm-error" id="wm-error" role="alert" style="display:none;"></div>
            </div>
            <div class="wm-footer">
                <button class="btn" id="wm-cancel" type="button">${escapeHtml(t('common.cancel', {}, lang))}</button>
                <button class="btn btn-primary" id="wm-save" type="button">${escapeHtml(t('modal.saveWidget', {}, lang))}</button>
            </div>
        `;

        shell.querySelector('#wm-title').oninput = (e) => { legacy.title = e.target.value; };
        shell.querySelector('#wm-project').onchange = (e) => { legacy.projectId = e.target.value; };
        shell.querySelector('#wm-table').onchange = (e) => { legacy.table = e.target.value; };
        shell.querySelector('#wm-metric').onchange = (e) => { legacy.metric = e.target.value; };
        shell.querySelector('#wm-dimension').oninput = (e) => { legacy.dimension = e.target.value; };
        shell.querySelector('#wm-formula').oninput = (e) => { legacy.formula = e.target.value; };
        shell.querySelector('#wm-legacy-chart').onchange = (e) => { legacy.chartType = e.target.value; };
        shell.querySelector('#wm-legacy-palette').onchange = (e) => { legacy.colorPalette = e.target.value; };
        shell.querySelector('#wm-width').onchange = (e) => { legacy.widthSpan = e.target.value; };
        shell.querySelector('#wm-height').onchange = (e) => { legacy.heightSpan = e.target.value; };
        shell.querySelector('#wm-legend').onchange = (e) => { legacy.showLegend = e.target.checked; };
        shell.querySelector('#wm-grid').onchange = (e) => { legacy.showGridlines = e.target.checked; };

        shell.querySelector('#wm-upgrade').onclick = () => {
            const upgraded = upgradeLegacyWidget(legacy, fallbackProject);
            if (!upgraded) {
                showError(t('legacy.upgradeFailed'));
                return;
            }
            draft = upgraded;
            isLegacy = false;
            renderEditor();
        };

        shell.querySelector('#wm-close').onclick = closeModal;
        shell.querySelector('#wm-cancel').onclick = closeModal;
        shell.querySelector('#wm-save').onclick = saveWidget;
    }

    function showError(message) {
        const el = shell.querySelector('#wm-error');
        if (!el) return;
        el.textContent = message;
        el.style.display = message ? '' : 'none';
    }

    async function saveWidget() {
        showError('');
        let finalWidget;
        if (isLegacy) {
            if (!draft.title || !draft.title.trim()) { showError(t('editor.enterTitle')); return; }
            if (!draft.projectId) { showError(t('editor.chooseProject')); return; }
            finalWidget = normalizeWidget(draft, fallbackProject);
        } else if (isCatalog) {
            const candidate = normalizeWidget({ ...draft }, fallbackProject);
            if (!candidate) {
                showError(t('editor.unsupportedQuery'));
                return;
            }
            const error = validateWidgetDraft(candidate);
            if (error) {
                showError(error);
                return;
            }
            finalWidget = candidate;
        } else {
            const candidate = normalizeWidget({
                ...draft,
                metric: { ...draft.metric, query: getQuery() }
            }, fallbackProject);
            if (!candidate) {
                showError(t('editor.unsupportedQuery'));
                return;
            }
            const error = validateWidgetDraft(candidate);
            if (error) {
                showError(error);
                return;
            }
            finalWidget = candidate;
        }
        if (!finalWidget) {
            showError(t('editor.invalidWidget'));
            return;
        }
        if (editing) widgets[editingIndex] = finalWidget;
        else widgets.push(finalWidget);
        closeModal();
        await renderAllWidgets();
    }

    renderEditor();
}

export function closeWidgetModal() {
    closeModal();
}
