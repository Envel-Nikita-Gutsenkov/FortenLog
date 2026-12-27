// Widget presets, dashboard templates and pure helpers for the Custom Dashboard Builder.
// Everything here is dependency-free so it can be shared by views and unit tests.

import { getLang, t } from './i18n.js';

export const WIDGET_ENGINE = 'metrics';
export const CATALOG_ENGINE = 'catalog';

export const PALETTES = [
    {
        id: 'neon_grape',
        name: 'Neon Grape',
        accent: '#6c5ce7',
        colors: ['#6c5ce7', '#a29bfe', '#fd79a8', '#fdcb6e', '#0984e3', '#00cec9']
    },
    {
        id: 'cyberpunk',
        name: 'Cyberpunk',
        accent: '#fd79a8',
        colors: ['#ffeaa7', '#fd79a8', '#00cec9', '#e17055', '#74b9ff', '#a29bfe']
    },
    {
        id: 'toxic_mint',
        name: 'Toxic Mint',
        accent: '#00b894',
        colors: ['#00b894', '#55efc4', '#00cec9', '#81ecec', '#fab1a0', '#ffeaa7']
    },
    {
        id: 'ocean_breeze',
        name: 'Ocean Breeze',
        accent: '#0984e3',
        colors: ['#0984e3', '#74b9ff', '#00b894', '#a29bfe', '#fd79a8', '#fdcb6e']
    },
    {
        id: 'sunset',
        name: 'Sunset',
        accent: '#e17055',
        colors: ['#e17055', '#fdcb6e', '#fd79a8', '#fab1a0', '#a29bfe', '#ffeaa7']
    }
];

export const PALETTE_MAP = Object.fromEntries(PALETTES.map(p => [p.id, p]));

export function paletteFor(id) {
    return PALETTE_MAP[id] || PALETTE_MAP.neon_grape;
}

export const QUERY_TYPES = [
    'unique_users',
    'count_series',
    'unique_users_series',
    'new_returning',
    'ratio_series',
    'funnel',
    'retention',
    'latest_distribution',
    'distribution',
    'version_timeline',
    'current_version_share',
    'paired_outcomes',
    'cumulative_delta',
    'sum_series',
    'sum_rows',
    'percent_of_sum',
    'stats',
    'error_free_users'
];

export const QUERY_TYPE_LABELS = {
    unique_users: 'Unique users KPI',
    count_series: 'Event count over time',
    unique_users_series: 'Unique users over time',
    new_returning: 'New vs returning users',
    ratio_series: 'Ratio over time',
    funnel: 'Conversion funnel',
    retention: 'Retention',
    latest_distribution: 'Latest value per user',
    distribution: 'Event distribution',
    version_timeline: 'Version timeline',
    current_version_share: 'Latest version share KPI',
    paired_outcomes: 'Paired outcomes',
    cumulative_delta: 'Cumulative delta',
    sum_series: 'Sum over time',
    sum_rows: 'Sum by row',
    percent_of_sum: 'Percent of sum KPI',
    stats: 'Numeric percentiles',
    error_free_users: 'Error-free users KPI'
};

export const UNITS = [
    { id: 'count', name: 'Count' },
    { id: 'users', name: 'Users' },
    { id: 'percent', name: 'Percent' },
    { id: 'ratio', name: 'Ratio' },
    { id: 'seconds', name: 'Seconds' },
    { id: 'bytes', name: 'Bytes' },
    { id: 'bytes_per_sec', name: 'Bytes / sec' }
];

export const DIMENSIONS = [
    { id: 'name', name: 'Event name / error title' },
    { id: 'version', name: 'App version' },
    { id: 'os', name: 'Operating system' },
    { id: 'arch', name: 'CPU architecture' },
    { id: 'os_version', name: 'OS version' },
    { id: 'ram_bytes', name: 'RAM size' },
    { id: 'user', name: 'User / device id' },
    { id: '__custom__', name: 'Custom payload property…' }
];

export const CONDITION_FIELDS = [
    { id: 'name', name: 'Event name / title' },
    { id: 'kind', name: 'Source (posthog / sentry)' },
    { id: 'os', name: 'Operating system' },
    { id: 'version', name: 'App version' },
    { id: 'arch', name: 'CPU architecture' },
    { id: 'os_version', name: 'OS version' },
    { id: 'ram_bytes', name: 'RAM size' },
    { id: '__prop__', name: 'Payload property…' }
];

export const CONDITION_OPS = [
    { id: 'eq', name: 'equals' },
    { id: 'ne', name: 'not equals' },
    { id: 'contains', name: 'contains' },
    { id: 'gt', name: '>' },
    { id: 'gte', name: '≥' },
    { id: 'lt', name: '<' },
    { id: 'lte', name: '≤' },
    { id: 'in', name: 'is one of' },
    { id: 'exists', name: 'exists' },
    { id: 'not_exists', name: 'does not exist' }
];

export function allowedChartsForQuery(type) {
    switch (type) {
        case 'unique_users':
        case 'current_version_share':
        case 'error_free_users':
        case 'percent_of_sum':
            return ['kpi'];
        case 'count_series':
            return ['line', 'bar', 'kpi'];
        case 'unique_users_series':
        case 'new_returning':
        case 'ratio_series':
        case 'version_timeline':
        case 'sum_series':
        case 'cumulative_delta':
            return ['line', 'bar'];
        case 'paired_outcomes':
            return ['bar', 'line'];
        case 'distribution':
        case 'latest_distribution':
        case 'sum_rows':
            return ['horizontal_bar', 'bar', 'pie', 'doughnut', 'table'];
        case 'funnel':
            return ['funnel'];
        case 'retention':
            return ['table'];
        case 'stats':
            return ['table'];
        default:
            return ['bar', 'line', 'table'];
    }
}

const CHART_NAMES = {
    kpi: 'KPI card',
    line: 'Line chart',
    bar: 'Bar chart',
    horizontal_bar: 'Horizontal bars',
    pie: 'Pie chart',
    doughnut: 'Doughnut chart',
    funnel: 'Funnel',
    table: 'Table',
    stats: 'Stats table'
};

export function chartName(chart) {
    return CHART_NAMES[chart] || chart;
}

const CHART_KINDS = {
    kpi: ['kpi'],
    timeseries: ['line', 'bar'],
    distribution: ['horizontal_bar', 'bar', 'pie', 'doughnut', 'table'],
    funnel: ['funnel'],
    table: ['table'],
    stats: ['table', 'stats'],
    outcomes: ['bar', 'line']
};

export function allowedChartsForKind(kind) {
    return CHART_KINDS[kind] || ['bar', 'line', 'table'];
}

function selector(overrides = {}) {
    const sel = { events: ['*'] };
    if (overrides.event_kind) sel.event_kind = overrides.event_kind;
    if (Array.isArray(overrides.events) && overrides.events.length > 0) {
        sel.events = overrides.events;
    }
    if (Array.isArray(overrides.conditions) && overrides.conditions.length > 0) {
        sel.conditions = overrides.conditions;
    }
    return sel;
}

export function normalizeSelector(sel) {
    const src = (sel && typeof sel === 'object') ? sel : {};
    const out = {};
    if (Array.isArray(src.events) && src.events.length > 0) {
        out.events = src.events;
    } else {
        out.events = ['*'];
    }
    if (src.event_kind && ['posthog', 'sentry'].includes(src.event_kind)) {
        out.event_kind = src.event_kind;
    }
    const conditions = Array.isArray(src.conditions)
        ? src.conditions
        : (Array.isArray(src.where) ? src.where : []);
    if (conditions.length > 0) {
        out.conditions = conditions;
    }
    return out;
}

function baseWidget(projectId, config) {
    return {
        engine: WIDGET_ENGINE,
        presetId: config.presetId || '',
        title: config.title || 'Untitled Widget',
        projectId: projectId || '',
        metric: {
            id: 'main',
            unit: config.unit || 'count',
            kind: config.kind || '',
            chart: config.chart || 'bar',
            query: config.query,
            description: config.description || '',
            note: config.note || ''
        },
        widthSpan: config.widthSpan || '2',
        heightSpan: config.heightSpan || 'medium',
        colorPalette: config.colorPalette || 'neon_grape',
        showLegend: config.showLegend === true,
        showGridlines: config.showGridlines === true,
        xAxisLabel: config.xAxisLabel || '',
        yAxisLabel: config.yAxisLabel || ''
    };
}

function funnelStep(label, events) {
    return { label, events };
}

export const WIDGET_PRESETS = [
    {
        id: 'kpi_active_users',
        category: 'kpi',
        title: 'Active Users',
        description: 'Unique users seen in the selected range.',
        badge: 'KPI',
        preview: 'kpi',
        accent: '#6c5ce7',
        widthSpan: '1',
        heightSpan: 'small',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'kpi_active_users',
            title: 'Active Users',
            unit: 'users',
            kind: 'kpi',
            chart: 'kpi',
            query: { type: 'unique_users' },
            widthSpan: '1',
            heightSpan: 'small',
            colorPalette: 'neon_grape'
        })
    },
    {
        id: 'kpi_total_events',
        category: 'kpi',
        title: 'Total Events',
        description: 'All telemetry events in the selected range.',
        badge: 'KPI',
        preview: 'kpi',
        accent: '#00cec9',
        widthSpan: '1',
        heightSpan: 'small',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'kpi_total_events',
            title: 'Total Events',
            unit: 'count',
            kind: 'kpi',
            chart: 'kpi',
            query: { type: 'count_series' },
            widthSpan: '1',
            heightSpan: 'small',
            colorPalette: 'toxic_mint'
        })
    },
    {
        id: 'kpi_error_free',
        category: 'kpi',
        title: 'Error-Free Users',
        description: 'Share of active users with no error events.',
        badge: 'KPI',
        preview: 'kpi',
        accent: '#00b894',
        widthSpan: '1',
        heightSpan: 'small',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'kpi_error_free',
            title: 'Error-Free Users',
            unit: 'percent',
            kind: 'kpi',
            chart: 'kpi',
            query: {
                type: 'error_free_users',
                active: selector(),
                errors: selector({ event_kind: 'sentry' })
            },
            widthSpan: '1',
            heightSpan: 'small',
            colorPalette: 'toxic_mint'
        })
    },
    {
        id: 'kpi_latest_version',
        category: 'kpi',
        title: 'Latest Version Share',
        description: 'Users already on the newest reported version.',
        badge: 'KPI',
        preview: 'kpi',
        accent: '#fd79a8',
        widthSpan: '1',
        heightSpan: 'small',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'kpi_latest_version',
            title: 'Latest Version Share',
            unit: 'percent',
            kind: 'kpi',
            chart: 'kpi',
            query: { type: 'current_version_share' },
            widthSpan: '1',
            heightSpan: 'small',
            colorPalette: 'sunset'
        })
    },
    {
        id: 'events_over_time',
        category: 'trends',
        title: 'Events Over Time',
        description: 'Telemetry volume grouped by time interval.',
        badge: 'Trend',
        preview: 'line',
        accent: '#0984e3',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'events_over_time',
            title: 'Events Over Time',
            unit: 'count',
            kind: 'timeseries',
            chart: 'line',
            query: { type: 'count_series' },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'ocean_breeze',
            showGridlines: true,
            xAxisLabel: 'Time',
            yAxisLabel: 'Events'
        })
    },
    {
        id: 'users_over_time',
        category: 'trends',
        title: 'Active Users Trend',
        description: 'Unique users grouped by time interval.',
        badge: 'Trend',
        preview: 'line',
        accent: '#a29bfe',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'users_over_time',
            title: 'Active Users Trend',
            unit: 'users',
            kind: 'timeseries',
            chart: 'line',
            query: { type: 'unique_users_series' },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'neon_grape',
            showGridlines: true,
            xAxisLabel: 'Time',
            yAxisLabel: 'Users'
        })
    },
    {
        id: 'new_vs_returning',
        category: 'users',
        title: 'New vs Returning Users',
        description: 'Audience growth split by first-seen date.',
        badge: 'Cohort',
        preview: 'line',
        accent: '#00cec9',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'new_vs_returning',
            title: 'New vs Returning Users',
            unit: 'users',
            kind: 'timeseries',
            chart: 'line',
            query: { type: 'new_returning' },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'ocean_breeze',
            showLegend: true,
            showGridlines: true,
            xAxisLabel: 'Time',
            yAxisLabel: 'Users'
        })
    },
    {
        id: 'events_bar',
        category: 'trends',
        title: 'Events by Interval',
        description: 'Compact bars for comparison across buckets.',
        badge: 'Trend',
        preview: 'bars',
        accent: '#fdcb6e',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'events_bar',
            title: 'Events by Interval',
            unit: 'count',
            kind: 'timeseries',
            chart: 'bar',
            query: { type: 'count_series' },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            showGridlines: true,
            xAxisLabel: 'Time',
            yAxisLabel: 'Events'
        })
    },
    {
        id: 'event_breakdown',
        category: 'breakdowns',
        title: 'Event Breakdown',
        description: 'Most frequent event names.',
        badge: 'Breakdown',
        preview: 'bars',
        accent: '#fdcb6e',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'event_breakdown',
            title: 'Event Breakdown',
            unit: 'count',
            kind: 'distribution',
            chart: 'bar',
            query: { type: 'distribution', dimension: 'name', unique_users: true, limit: 10 },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            showGridlines: true
        })
    },
    {
        id: 'platform_share',
        category: 'breakdowns',
        title: 'Platform Share',
        description: 'Users grouped by operating system.',
        badge: 'Breakdown',
        preview: 'donut',
        accent: '#55efc4',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'platform_share',
            title: 'Platform Share',
            unit: 'users',
            kind: 'distribution',
            chart: 'doughnut',
            query: { type: 'latest_distribution', dimension: 'os', unknown_label: true, limit: 8 },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'toxic_mint',
            showLegend: true
        })
    },
    {
        id: 'version_adoption',
        category: 'breakdowns',
        title: 'Version Adoption',
        description: 'Users on each app version.',
        badge: 'Release',
        preview: 'bars',
        accent: '#ff7675',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'version_adoption',
            title: 'Version Adoption',
            unit: 'users',
            kind: 'distribution',
            chart: 'horizontal_bar',
            query: { type: 'latest_distribution', dimension: 'version', unknown_label: true, limit: 8 },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            showGridlines: true
        })
    },
    {
        id: 'top_issues',
        category: 'reliability',
        title: 'Top Issues',
        description: 'Most frequent error groups from Sentry.',
        badge: 'Errors',
        preview: 'bars',
        accent: '#e17055',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'top_issues',
            title: 'Top Issues',
            unit: 'count',
            kind: 'distribution',
            chart: 'horizontal_bar',
            query: {
                type: 'distribution',
                event_kind: 'sentry',
                dimension: 'name',
                group_first_line: true,
                exclude_empty: true,
                limit: 8
            },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            showGridlines: true
        })
    },
    {
        id: 'errors_over_time',
        category: 'reliability',
        title: 'Errors Over Time',
        description: 'Sentry error volume grouped by time interval.',
        badge: 'Errors',
        preview: 'line',
        accent: '#d63031',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'errors_over_time',
            title: 'Errors Over Time',
            unit: 'count',
            kind: 'timeseries',
            chart: 'line',
            query: { type: 'count_series', event_kind: 'sentry' },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            showGridlines: true,
            xAxisLabel: 'Time',
            yAxisLabel: 'Errors'
        })
    },
    {
        id: 'ram_distribution',
        category: 'users',
        title: 'Memory Footprint',
        description: 'Users grouped by reported RAM size.',
        badge: 'Device',
        preview: 'donut',
        accent: '#74b9ff',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'ram_distribution',
            title: 'Memory Footprint',
            unit: 'users',
            kind: 'distribution',
            chart: 'doughnut',
            query: {
                type: 'latest_distribution',
                dimension: 'ram_bytes',
                format: 'bytes',
                unknown_label: true,
                limit: 8
            },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'ocean_breeze',
            showLegend: true
        })
    },
    {
        id: 'catalog_table',
        category: 'breakdowns',
        title: 'Event Name Table',
        description: 'Ranked event counts in a compact table.',
        badge: 'Table',
        preview: 'table',
        accent: '#81ecec',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'catalog_table',
            title: 'Event Name Table',
            unit: 'count',
            kind: 'distribution',
            chart: 'table',
            query: { type: 'distribution', dimension: 'name', limit: 15 },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'toxic_mint'
        })
    },
    {
        id: 'retention_cohort',
        category: 'advanced',
        title: 'Retention',
        description: 'Return rate on key days after first seen.',
        badge: 'Cohort',
        preview: 'table',
        accent: '#a29bfe',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'retention_cohort',
            title: 'Retention',
            unit: 'percent',
            kind: 'table',
            chart: 'table',
            query: { type: 'retention', days: [1, 7, 30] },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'neon_grape'
        })
    },
    {
        id: 'conversion_funnel',
        category: 'advanced',
        title: 'Conversion Funnel',
        description: 'Set step event names to track conversion.',
        badge: 'Funnel',
        preview: 'funnel',
        accent: '#fdcb6e',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'conversion_funnel',
            title: 'Conversion Funnel',
            unit: 'percent',
            kind: 'funnel',
            chart: 'funnel',
            query: {
                type: 'funnel',
                steps: [
                    funnelStep('Step 1', ['step_1']),
                    funnelStep('Step 2', ['step_2']),
                    funnelStep('Step 3', ['step_3'])
                ]
            },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'sunset',
            note: 'Edit the widget and set the event name for each funnel step.'
        })
    },
    {
        id: 'numeric_stats',
        category: 'advanced',
        title: 'Numeric Property Stats',
        description: 'Median and percentiles of a numeric property.',
        badge: 'Stats',
        preview: 'table',
        accent: '#81ecec',
        widthSpan: '2',
        heightSpan: 'medium',
        build: (projectId) => baseWidget(projectId, {
            presetId: 'numeric_stats',
            title: 'Numeric Property Stats',
            unit: 'count',
            kind: 'stats',
            chart: 'table',
            query: { type: 'stats', field: 'duration_ms', percentiles: [50, 95] },
            widthSpan: '2',
            heightSpan: 'medium',
            colorPalette: 'ocean_breeze'
        })
    }
];

export function getPreset(id) {
    return WIDGET_PRESETS.find(p => p.id === id) || null;
}

export function createWidgetFromPreset(presetId, projectId) {
    const preset = getPreset(presetId);
    if (!preset) return null;
    const widget = preset.build(projectId || '');
    return JSON.parse(JSON.stringify(widget));
}

/** Build a widget bound to a project metric from the metrics catalog. */
export function createWidgetFromCatalogMetric(metric, projectId) {
    if (!metric || !metric.id) return null;
    const kind = metric.kind || metric.query_kind || '';
    const allowed = allowedChartsForKind(kind);
    const chart = metric.chart && allowed.includes(metric.chart) ? metric.chart : (allowed[0] || 'bar');
    const isKpi = kind === 'kpi' || chart === 'kpi';
    return normalizeWidget({
        engine: CATALOG_ENGINE,
        presetId: '',
        metricId: metric.id,
        title: metric.title || metric.id,
        projectId: projectId || '',
        kind,
        chart,
        unit: metric.unit || 'count',
        description: metric.description || '',
        note: '',
        widthSpan: isKpi ? '1' : '2',
        heightSpan: isKpi ? 'small' : 'medium',
        colorPalette: 'neon_grape',
        showLegend: ['pie', 'doughnut'].includes(chart),
        showGridlines: ['line', 'bar', 'horizontal_bar'].includes(chart),
        xAxisLabel: '',
        yAxisLabel: ''
    }, projectId || '');
}

export const PRESET_CATEGORIES = [
    { id: 'all', name: 'All widgets' },
    { id: 'kpi', name: 'KPI' },
    { id: 'trends', name: 'Trends' },
    { id: 'breakdowns', name: 'Breakdowns' },
    { id: 'users', name: 'Users' },
    { id: 'reliability', name: 'Reliability' },
    { id: 'advanced', name: 'Advanced' }
];

export const DASHBOARD_TEMPLATES = [
    {
        id: 'product_overview',
        name: 'Product Overview',
        title: 'Product Overview',
        description: 'Core product KPIs, activity trends, audience mix and platform share.',
        preview: 'overview',
        accent: '#6c5ce7',
        presets: [
            'kpi_active_users',
            'kpi_total_events',
            'kpi_error_free',
            'kpi_latest_version',
            'events_over_time',
            'users_over_time',
            'event_breakdown',
            'platform_share'
        ]
    },
    {
        id: 'reliability',
        name: 'Reliability & Errors',
        title: 'Reliability & Errors',
        description: 'Error volume, top issues, error-free users and version health.',
        preview: 'reliability',
        accent: '#e17055',
        presets: [
            'kpi_total_events',
            'kpi_error_free',
            'errors_over_time',
            'top_issues',
            'version_adoption',
            'platform_share'
        ]
    },
    {
        id: 'engagement',
        name: 'Engagement & Retention',
        title: 'Engagement & Retention',
        description: 'Audience growth, retention, funnel and device footprint.',
        preview: 'engagement',
        accent: '#00cec9',
        presets: [
            'kpi_active_users',
            'kpi_total_events',
            'new_vs_returning',
            'retention_cohort',
            'conversion_funnel',
            'ram_distribution'
        ]
    },
    {
        id: 'platform',
        name: 'Platform & Releases',
        title: 'Platform & Releases',
        description: 'Version adoption, platforms, memory footprint and volume.',
        preview: 'platform',
        accent: '#0984e3',
        presets: [
            'kpi_latest_version',
            'kpi_active_users',
            'version_adoption',
            'platform_share',
            'ram_distribution',
            'events_over_time'
        ]
    }
];

export function createTemplateWidgets(templateId, projectId) {
    const template = DASHBOARD_TEMPLATES.find(t => t.id === templateId);
    if (!template) return [];
    return template.presets
        .map(id => createWidgetFromPreset(id, projectId))
        .filter(Boolean);
}

// ---------------------------------------------------------------------------
// Widget normalization and request building
// ---------------------------------------------------------------------------

function normalizeEngineQuery(query) {
    if (!query || typeof query !== 'object' || typeof query.type !== 'string') return null;
    const type = query.type;
    if (!QUERY_TYPES.includes(type)) return null;
    const q = JSON.parse(JSON.stringify(query));

    if (['unique_users', 'unique_users_series', 'new_returning', 'version_timeline', 'current_version_share'].includes(type)) {
        return { type, ...normalizeSelector(q), ...(q.window_days ? { window_days: q.window_days } : {}) };
    }
    if (type === 'count_series') {
        const out = { type, ...normalizeSelector(q) };
        if (Array.isArray(q.series)) {
            out.series = q.series.map(item => {
                const sel = normalizeSelector(item);
                const entry = {
                    label: item.label || 'Series',
                    ...sel
                };
                if (item.no_data) entry.no_data = true;
                return entry;
            });
        }
        return out;
    }
    if (type === 'ratio_series' || type === 'paired_outcomes') {
        if (type === 'ratio_series') {
            return {
                type,
                ...(q.label ? { label: q.label } : {}),
                numerator: normalizeSelector(q.numerator),
                denominator: normalizeSelector(q.denominator)
            };
        }
        const out = {
            type,
            start: normalizeSelector(q.start),
            end: normalizeSelector(q.end)
        };
        if (q.outcome_field) out.outcome_field = q.outcome_field;
        if (q.success_value !== undefined && q.success_value !== null && q.success_value !== '') {
            out.success_value = q.success_value;
        }
        return out;
    }
    if (type === 'funnel') {
        const steps = Array.isArray(q.steps) ? q.steps : [];
        return {
            type,
            steps: steps.map(step => ({
                label: step.label || 'Step',
                ...normalizeSelector(step)
            }))
        };
    }
    if (type === 'retention') {
        return {
            type,
            ...normalizeSelector(q),
            days: Array.isArray(q.days) && q.days.length > 0 ? q.days : [1, 7, 30]
        };
    }
    if (type === 'latest_distribution') {
        const out = {
            type,
            ...normalizeSelector(q),
            dimension: q.dimension || 'os'
        };
        ['exclude_empty', 'unknown_label', 'format', 'limit'].forEach(key => {
            if (q[key] !== undefined && q[key] !== '') out[key] = q[key];
        });
        return out;
    }
    if (type === 'distribution') {
        const out = {
            type,
            ...normalizeSelector(q),
            dimension: q.dimension || 'name'
        };
        ['group_first_line', 'unique_users', 'exclude_empty', 'format', 'limit'].forEach(key => {
            if (q[key] !== undefined && q[key] !== '') out[key] = q[key];
        });
        return out;
    }
    if (type === 'sum_series' || type === 'sum_rows') {
        const out = { type, ...normalizeSelector(q) };
        if (q.label) out.label = q.label;
        if (Array.isArray(q.fields)) out.fields = q.fields;
        if (Array.isArray(q.rows)) out.rows = q.rows;
        return out;
    }
    if (type === 'percent_of_sum') {
        return {
            type,
            ...normalizeSelector(q),
            numerator_fields: Array.isArray(q.numerator_fields) ? q.numerator_fields : [],
            denominator_fields: Array.isArray(q.denominator_fields) ? q.denominator_fields : []
        };
    }
    if (type === 'stats') {
        const out = { type, ...normalizeSelector(q) };
        if (q.field) out.field = q.field;
        if (Array.isArray(q.numerator_fields)) out.numerator_fields = q.numerator_fields;
        if (q.denominator_field) out.denominator_field = q.denominator_field;
        if (Array.isArray(q.percentiles)) out.percentiles = q.percentiles;
        return out;
    }
    if (type === 'error_free_users') {
        return {
            type,
            ...normalizeSelector(q.active),
            active: normalizeSelector(q.active),
            errors: normalizeSelector(q.errors)
        };
    }
    if (type === 'cumulative_delta') {
        return {
            type,
            ...normalizeSelector(q),
            counters: Array.isArray(q.counters) ? q.counters : []
        };
    }
    return q;
}

function normalizeMeta(w) {
    const widthSpan = ['1', '2', '3', '4'].includes(String(w.widthSpan)) ? String(w.widthSpan) : '2';
    const heightSpan = ['small', 'medium', 'large'].includes(w.heightSpan) ? w.heightSpan : 'medium';
    return {
        widthSpan,
        heightSpan,
        colorPalette: PALETTE_MAP[w.colorPalette] ? w.colorPalette : 'neon_grape',
        showLegend: Boolean(w.showLegend),
        showGridlines: Boolean(w.showGridlines),
        xAxisLabel: typeof w.xAxisLabel === 'string' ? w.xAxisLabel : '',
        yAxisLabel: typeof w.yAxisLabel === 'string' ? w.yAxisLabel : ''
    };
}

export function normalizeWidget(widget, fallbackProjectId = '') {
    if (!widget || typeof widget !== 'object' || Array.isArray(widget)) return null;
    const w = { ...widget };
    const meta = normalizeMeta(w);

    if (w.engine === CATALOG_ENGINE || (typeof w.metricId === 'string' && !w.metric && w.engine !== 'legacy')) {
        return {
            ...w,
            engine: CATALOG_ENGINE,
            presetId: '',
            metricId: typeof w.metricId === 'string' ? w.metricId.trim() : '',
            title: typeof w.title === 'string' && w.title.trim() ? w.title.trim() : '',
            projectId: w.projectId || fallbackProjectId || '',
            kind: typeof w.kind === 'string' ? w.kind : '',
            chart: typeof w.chart === 'string' && w.chart ? w.chart : '',
            unit: UNITS.some(u => u.id === w.unit) ? w.unit : '',
            description: typeof w.description === 'string' ? w.description : '',
            note: typeof w.note === 'string' ? w.note : '',
            ...meta
        };
    }

    const isMetric = w.engine === WIDGET_ENGINE
        || (w.metric && typeof w.metric === 'object' && w.metric.query);
    if (isMetric) {
        const metric = (w.metric && typeof w.metric === 'object') ? w.metric : {};
        const query = normalizeEngineQuery(metric.query);
        if (!query) return null;
        return {
            ...w,
            engine: WIDGET_ENGINE,
            presetId: typeof w.presetId === 'string' ? w.presetId : '',
            title: typeof w.title === 'string' && w.title.trim() ? w.title.trim() : 'Untitled Widget',
            projectId: w.projectId || fallbackProjectId || '',
            metric: {
                id: 'main',
                unit: UNITS.some(u => u.id === metric.unit) ? metric.unit : 'count',
                kind: typeof metric.kind === 'string' ? metric.kind : '',
                chart: typeof metric.chart === 'string' && metric.chart ? metric.chart : 'bar',
                query,
                description: typeof metric.description === 'string' ? metric.description : '',
                note: typeof metric.note === 'string' ? metric.note : ''
            },
            ...meta
        };
    }

    // Legacy custom query widget (events / sessions tables).
    const table = ['events', 'sessions'].includes(w.table) ? w.table : 'events';
    const metric = ['count', 'unique_users', 'errors'].includes(w.metric) ? w.metric : 'count';
    const chartType = ['bar', 'line', 'pie', 'doughnut', 'polarArea', 'radar', 'kpi'].includes(w.chartType)
        ? w.chartType
        : 'bar';
    return {
        ...w,
        engine: 'legacy',
        title: typeof w.title === 'string' && w.title.trim() ? w.title.trim() : 'Untitled Widget',
        projectId: w.projectId || fallbackProjectId || '',
        table,
        metric,
        dimension: typeof w.dimension === 'string' && w.dimension ? w.dimension : 'os',
        formula: typeof w.formula === 'string' ? w.formula : '',
        filters: Array.isArray(w.filters)
            ? w.filters.filter(f => f && typeof f.column === 'string' && typeof f.value === 'string')
            : [],
        chartType,
        ...meta
    };
}

export function buildMetricRequest(widget, range = {}) {
    if (!widget || !widget.projectId) return null;
    const r = range || {};
    const lang = r.lang || getLang();
    const payload = { project_id: widget.projectId };
    if (r.from) payload.from = r.from;
    if (r.to) payload.to = r.to;
    if (['day', 'week', 'month'].includes(r.granularity)) payload.granularity = r.granularity;
    const filters = {};
    if (r.filters && typeof r.filters === 'object') {
        if (r.filters.version) filters.version = r.filters.version;
        if (r.filters.os) filters.os = r.filters.os;
    }
    if (Object.keys(filters).length > 0) payload.filters = filters;
    payload.lang = lang;

    if (widget.engine === CATALOG_ENGINE) {
        if (!widget.metricId) return null;
        payload.metric = widget.metricId;
        return payload;
    }

    if (widget.engine !== WIDGET_ENGINE) return null;
    const metric = widget.metric || {};
    const query = normalizeEngineQuery(metric.query);
    if (!query) return null;

    const metricConfig = {
        id: 'main',
        section: 'widget',
        title: widget.title || 'Metric',
        unit: metric.unit || 'count',
        kind: metric.kind || '',
        chart: metric.chart || 'bar',
        query
    };
    if (metric.description) metricConfig.description = metric.description;
    if (metric.note) metricConfig.note = metric.note;

    payload.metric = 'main';
    payload.config = {
        settings: {},
        sections: [{ id: 'widget', title: 'Widget' }],
        metrics: [metricConfig]
    };
    return payload;
}

export function computeDateRange(rangeKey, now = new Date()) {
    const toDate = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate()));
    const iso = (d) => d.toISOString().slice(0, 10);
    const daysFor = { '7d': 7, '30d': 30, '90d': 90 };
    const days = daysFor[rangeKey];
    if (!days) return { from: '', to: '' };
    const fromDate = new Date(toDate.getTime() - (days - 1) * 86400000);
    return { from: iso(fromDate), to: iso(toDate) };
}

export function validateWidgetJSON(parsed, fallbackProjectId = '') {
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new Error(t('validate.widgetJsonObject'));
    }
    if (typeof parsed.title !== 'string' || !parsed.title.trim()) {
        throw new Error(t('validate.titleRequired'));
    }
    const source = { ...parsed };
    if (!source.projectId) source.projectId = fallbackProjectId;

    if (source.engine === CATALOG_ENGINE) {
        const normalized = normalizeWidget(source, fallbackProjectId);
        if (!normalized || !normalized.metricId) {
            throw new Error(t('validate.metricIdRequired'));
        }
        return normalized;
    }

    const looksMetric = source.engine === WIDGET_ENGINE
        || (source.metric && typeof source.metric === 'object' && source.metric.query);
    if (looksMetric) {
        const normalized = normalizeWidget(source, fallbackProjectId);
        if (!normalized) {
            throw new Error(t('validate.queryUnsupported'));
        }
        return normalized;
    }

    if (typeof source.table !== 'string' || !source.table.trim()) {
        throw new Error(t('validate.tableRequired'));
    }
    if (typeof source.metric !== 'string' || !source.metric.trim()) {
        throw new Error(t('validate.metricRequired'));
    }
    const normalized = normalizeWidget(source, fallbackProjectId);
    if (!normalized) throw new Error(t('validate.classicInvalid'));
    return normalized;
}

export function validateWidgetDraft(widget) {
    if (!widget || typeof widget !== 'object') return t('editor.invalidWidget');
    if (!widget.title || !widget.title.trim()) return t('validate.titleRequired');
    if (!widget.projectId) return t('validate.chooseProject');
    if (widget.engine === CATALOG_ENGINE) {
        return widget.metricId ? '' : t('validate.metricIdRequired');
    }
    if (widget.engine !== WIDGET_ENGINE) return '';
    const query = widget.metric && widget.metric.query;
    if (!query || !query.type) return t('validate.chooseQuery');
    if (query.type === 'distribution' || query.type === 'latest_distribution') {
        if (!query.dimension || !String(query.dimension).trim()) return t('validate.chooseDimension');
    }
    if (query.type === 'funnel') {
        if (!Array.isArray(query.steps) || query.steps.length < 2) {
            return t('validate.funnelSteps');
        }
        if (query.steps.some(s => !s.label || !String(s.label).trim())) {
            return t('validate.funnelLabels');
        }
    }
    if (query.type === 'retention') {
        if (!Array.isArray(query.days) || query.days.length === 0) {
            return t('validate.retentionDays');
        }
    }
    if (query.type === 'stats' && !query.field && !(Array.isArray(query.numerator_fields) && query.numerator_fields.length && query.denominator_field)) {
        return t('validate.numericField');
    }
    return '';
}

export function getQueryTypeFromWidget(widget) {
    if (!widget) return 'count_series';
    if (widget.engine === WIDGET_ENGINE) {
        return widget.metric && widget.metric.query ? widget.metric.query.type : 'count_series';
    }
    return '';
}

export function previewClass(preview) {
    return `preview-${preview || 'bars'}`;
}
