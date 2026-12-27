// Unit tests for the Custom Dashboard Builder preset/query helpers.
// Run with: node tests/frontend/dashboard_presets.test.mjs

import assert from 'node:assert/strict';
import {
    WIDGET_ENGINE,
    PALETTES,
    PALETTE_MAP,
    paletteFor,
    QUERY_TYPES,
    UNITS,
    WIDGET_PRESETS,
    PRESET_CATEGORIES,
    DASHBOARD_TEMPLATES,
    getPreset,
    createWidgetFromPreset,
    createTemplateWidgets,
    normalizeWidget,
    buildMetricRequest,
    computeDateRange,
    validateWidgetJSON,
    validateWidgetDraft,
    allowedChartsForQuery,
    previewClass
} from '../../ui/js/views/dashboard/presets.js';
import { setLang } from '../../ui/js/views/dashboard/i18n.js';

setLang('en');

// --- Presets catalogue ------------------------------------------------------
assert.ok(Array.isArray(WIDGET_PRESETS) && WIDGET_PRESETS.length >= 15, 'expected a rich preset catalogue');

const presetIds = new Set(WIDGET_PRESETS.map(p => p.id));
assert.equal(presetIds.size, WIDGET_PRESETS.length, 'preset ids must be unique');

const categoryIds = new Set(PRESET_CATEGORIES.map(c => c.id));
assert.ok(categoryIds.has('all'), 'category list includes "all"');
for (const preset of WIDGET_PRESETS) {
    assert.ok(preset.id && preset.title && preset.description, `preset ${preset.id} has metadata`);
    assert.ok(categoryIds.has(preset.category), `preset ${preset.id} uses a known category`);
    assert.equal(typeof preset.build, 'function', `preset ${preset.id} has build()`);
    assert.ok(Array.isArray(QUERY_TYPES) && typeof preset.build === 'function');
    const widget = createWidgetFromPreset(preset.id, 'proj-1');
    assert.ok(widget, `preset ${preset.id} builds a widget`);
    assert.equal(widget.engine, WIDGET_ENGINE);
    assert.equal(widget.projectId, 'proj-1');
    assert.equal(widget.presetId, preset.id);
    assert.ok(widget.metric && widget.metric.query, `preset ${preset.id} has a metric query`);
    const validationError = validateWidgetDraft(widget);
    assert.equal(validationError, '', `preset ${preset.id} draft is valid: ${validationError}`);
    assert.ok(UNITS.some(u => u.id === widget.metric.unit), `preset ${preset.id} uses a known unit`);
    assert.ok(
        allowedChartsForQuery(widget.metric.query.type).includes(widget.metric.chart),
        `preset ${preset.id} chart is allowed for query ${widget.metric.query.type}`
    );
    assert.ok(PALETTE_MAP[widget.colorPalette], `preset ${preset.id} uses a known palette`);
}

// Presets are isolated copies (mutating one does not affect the next build).
const a = createWidgetFromPreset('kpi_active_users', 'p');
const b = createWidgetFromPreset('kpi_active_users', 'p');
a.title = 'Changed';
assert.notEqual(b.title, 'Changed', 'preset builds must not share references');

assert.equal(getPreset('does_not_exist'), null);
assert.equal(createWidgetFromPreset('does_not_exist', 'p'), null);

// --- Palettes ---------------------------------------------------------------
for (const palette of PALETTES) {
    assert.ok(palette.id && Array.isArray(palette.colors) && palette.colors.length >= 4);
}
assert.equal(paletteFor('neon_grape').id, 'neon_grape');
assert.equal(paletteFor('unknown').id, PALETTES[0].id, 'unknown palette falls back safely');

// --- Dashboard templates ----------------------------------------------------
assert.ok(DASHBOARD_TEMPLATES.length >= 4, 'expected several dashboard templates');
for (const tpl of DASHBOARD_TEMPLATES) {
    assert.ok(tpl.id && tpl.name && tpl.description);
    assert.ok(Array.isArray(tpl.presets) && tpl.presets.length >= 4);
    for (const id of tpl.presets) {
        assert.ok(presetIds.has(id), `template ${tpl.id} references unknown preset ${id}`);
    }
    const widgets = createTemplateWidgets(tpl.id, 'proj-2');
    assert.equal(widgets.length, tpl.presets.length, `template ${tpl.id} builds all widgets`);
    for (const widget of widgets) {
        assert.equal(widget.projectId, 'proj-2');
        assert.equal(validateWidgetDraft(widget), '');
    }
}
assert.deepEqual(createTemplateWidgets('unknown_template', 'p'), []);

// --- Normalization round-trip ----------------------------------------------
for (const preset of WIDGET_PRESETS) {
    const widget = createWidgetFromPreset(preset.id, 'proj-1');
    const normalized = normalizeWidget(widget, '');
    assert.ok(normalized, `normalizeWidget keeps ${preset.id}`);
    assert.equal(normalized.engine, WIDGET_ENGINE);
    assert.equal(normalized.title, widget.title);
    assert.equal(normalized.projectId, 'proj-1');
    assert.equal(normalized.metric.query.type, widget.metric.query.type);
    assert.equal(normalized.metric.chart, widget.metric.chart);
    assert.equal(normalized.widthSpan, widget.widthSpan);
    assert.equal(normalized.heightSpan, widget.heightSpan);
    assert.equal(validateWidgetDraft(normalized), '', `normalized preset ${preset.id} stays valid`);
    assert.ok(buildMetricRequest(normalized, {}), `normalized preset ${preset.id} builds a metric request`);
}

assert.equal(normalizeWidget(null), null);
assert.equal(normalizeWidget([]), null);
assert.equal(normalizeWidget({ engine: WIDGET_ENGINE, metric: { query: { type: 'nope' } } }), null);
assert.equal(normalizeWidget({ engine: 'legacy', title: 'Bad table', table: 'nope' }).table, 'events');

// --- Metric request payload -------------------------------------------------
const kpi = createWidgetFromPreset('kpi_active_users', 'proj-9');
const payload = buildMetricRequest(kpi, { from: '2026-01-01', to: '2026-01-07', granularity: 'day', lang: 'en' });
assert.equal(payload.project_id, 'proj-9');
assert.equal(payload.metric, 'main');
assert.equal(payload.lang, 'en');
assert.equal(payload.from, '2026-01-01');
assert.equal(payload.to, '2026-01-07');
assert.equal(payload.granularity, 'day');
assert.equal(typeof payload.config.settings, 'object');
assert.ok(Array.isArray(payload.config.sections) && payload.config.sections.length === 1);
assert.ok(Array.isArray(payload.config.metrics) && payload.config.metrics.length === 1);
const metricConfig = payload.config.metrics[0];
assert.equal(metricConfig.id, 'main');
assert.equal(metricConfig.section, 'widget');
assert.equal(metricConfig.title, kpi.title);
assert.equal(metricConfig.query.type, 'unique_users');

// Invalid granularity is dropped; missing project returns null.
const noGranularity = buildMetricRequest(kpi, { granularity: 'hour' });
assert.equal('granularity' in noGranularity, false);
assert.equal(buildMetricRequest({ ...kpi, projectId: '' }, {}), null);
assert.equal(buildMetricRequest({ engine: 'legacy', projectId: 'p' }, {}), null);

// --- Date range computation -------------------------------------------------
assert.deepEqual(
    computeDateRange('7d', new Date('2026-01-10T12:34:56Z')),
    { from: '2026-01-04', to: '2026-01-10' }
);
assert.deepEqual(
    computeDateRange('30d', new Date('2026-01-30T00:00:00Z')),
    { from: '2026-01-01', to: '2026-01-30' }
);
assert.deepEqual(
    computeDateRange('90d', new Date('2026-04-01T00:00:00Z')),
    { from: '2026-01-02', to: '2026-04-01' }
);
assert.deepEqual(computeDateRange('all', new Date('2026-01-10T00:00:00Z')), { from: '', to: '' });
assert.deepEqual(computeDateRange('bogus', new Date('2026-01-10T00:00:00Z')), { from: '', to: '' });

// --- JSON import validation -------------------------------------------------
const roundTrip = validateWidgetJSON(JSON.parse(JSON.stringify(kpi)), 'fallback');
assert.equal(roundTrip.engine, WIDGET_ENGINE);
assert.equal(roundTrip.projectId, 'proj-9');

const withoutProject = createWidgetFromPreset('kpi_total_events', '');
delete withoutProject.projectId;
const filled = validateWidgetJSON(withoutProject, 'fallback');
assert.equal(filled.projectId, 'fallback', 'fallback project id is applied');

const legacyJson = {
    title: 'Legacy events',
    table: 'events',
    metric: 'count',
    dimension: 'os',
    chartType: 'bar'
};
const legacy = validateWidgetJSON(legacyJson, 'proj-legacy');
assert.equal(legacy.engine, 'legacy');
assert.equal(legacy.projectId, 'proj-legacy');
assert.equal(legacy.table, 'events');

assert.throws(() => validateWidgetJSON(null, 'p'), /JSON object/);
assert.throws(() => validateWidgetJSON([], 'p'), /JSON object/);
assert.throws(() => validateWidgetJSON({ table: 'events', metric: 'count' }, 'p'), /title is required/);
assert.throws(() => validateWidgetJSON({ title: 'Broken metric', metric: { query: { type: 'unknown_query' } } }, 'p'), /Unsupported metric query/);
assert.throws(() => validateWidgetJSON({ title: 'Missing table', metric: 'count' }, 'p'), /table is required/);
assert.throws(() => validateWidgetJSON({ title: 'Missing metric', table: 'events' }, 'p'), /metric is required/);

// --- Draft validation -------------------------------------------------------
assert.equal(validateWidgetDraft({ title: '', projectId: 'p' }), 'Widget title is required');
assert.equal(validateWidgetDraft({ title: 'T', projectId: '' }), 'Please choose a target project.');
assert.match(
    validateWidgetDraft({ title: 'T', projectId: 'p', engine: WIDGET_ENGINE, metric: { query: { type: 'funnel', steps: [{ label: 'A' }] } } }),
    /at least two steps/
);
assert.match(
    validateWidgetDraft({ title: 'T', projectId: 'p', engine: WIDGET_ENGINE, metric: { query: { type: 'distribution', dimension: '' } } }),
    /grouping dimension/
);
assert.match(
    validateWidgetDraft({ title: 'T', projectId: 'p', engine: WIDGET_ENGINE, metric: { query: { type: 'retention', days: [] } } }),
    /retention day/
);
assert.match(
    validateWidgetDraft({ title: 'T', projectId: 'p', engine: WIDGET_ENGINE, metric: { query: { type: 'stats', field: '' } } }),
    /numeric property/
);

// --- Misc helpers -----------------------------------------------------------
assert.equal(previewClass('kpi'), 'preview-kpi');
assert.equal(previewClass(''), 'preview-bars');
assert.equal(previewClass(undefined), 'preview-bars');
assert.ok(allowedChartsForQuery('funnel').includes('funnel'));
assert.ok(allowedChartsForQuery('unknown').length > 0);

console.log(`Dashboard preset checks passed (${WIDGET_PRESETS.length} presets, ${DASHBOARD_TEMPLATES.length} templates).`);
