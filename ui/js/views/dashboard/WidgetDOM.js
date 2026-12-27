import { api } from '../../api.js';
import { escapeHtml, escapeAttr } from '../../utils.js';
import {
    normalizeWidget,
    buildMetricRequest,
    paletteFor,
    getPreset,
    WIDGET_ENGINE,
    CATALOG_ENGINE
} from './presets.js';
import { getLang, t } from './i18n.js';
import {
    setFormatLang,
    formatUnit,
    formatPercent,
    formatNumber,
    formatBucketLabel,
    formatBucketFull
} from './formatters.js';

if (!window.activeDashboardCharts) {
    window.activeDashboardCharts = {};
}

/**
 * Safe arithmetic evaluator for legacy widget formulas.
 * Supports numbers, the variable A (the aggregated count), parentheses,
 * unary +/-, and the operators + - * / % ^. No eval/new Function.
 */
export function evaluateFormula(formula, valueA) {
    const src = String(formula ?? '');
    let i = 0;

    const skipWs = () => {
        while (i < src.length && /\s/.test(src[i])) i++;
    };

    const parseExpression = () => {
        let left = parseTerm();
        skipWs();
        while (i < src.length && (src[i] === '+' || src[i] === '-')) {
            const op = src[i++];
            const right = parseTerm();
            left = op === '+' ? left + right : left - right;
            skipWs();
        }
        return left;
    };

    const parseTerm = () => {
        let left = parsePower();
        skipWs();
        while (i < src.length && (src[i] === '*' || src[i] === '/' || src[i] === '%')) {
            const op = src[i++];
            const right = parsePower();
            if ((op === '/' || op === '%') && right === 0) throw new Error('Division by zero');
            left = op === '*' ? left * right : op === '/' ? left / right : left % right;
            skipWs();
        }
        return left;
    };

    const parsePower = () => {
        const base = parseUnary();
        skipWs();
        if (i < src.length && src[i] === '^') {
            i++;
            return Math.pow(base, parsePower());
        }
        return base;
    };

    const parseUnary = () => {
        skipWs();
        if (i < src.length && (src[i] === '+' || src[i] === '-')) {
            const op = src[i++];
            const val = parseUnary();
            return op === '-' ? -val : val;
        }
        return parsePrimary();
    };

    const parsePrimary = () => {
        skipWs();
        if (i >= src.length) throw new Error('Unexpected end of formula');
        const ch = src[i];
        if (ch === '(') {
            i++;
            const val = parseExpression();
            skipWs();
            if (src[i] !== ')') throw new Error('Unbalanced parenthesis');
            i++;
            return val;
        }
        if (ch === 'A' || ch === 'x' || ch === 'X') {
            i++;
            return Number(valueA) || 0;
        }
        if (/[0-9.]/.test(ch)) {
            const match = /^(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/.exec(src.slice(i));
            if (!match) throw new Error('Invalid number');
            i += match[0].length;
            const num = Number(match[0]);
            if (!Number.isFinite(num)) throw new Error('Invalid number');
            return num;
        }
        throw new Error(`Unsupported character in formula: ${ch}`);
    };

    const result = parseExpression();
    skipWs();
    if (i !== src.length) throw new Error('Unexpected trailing characters in formula');
    if (!Number.isFinite(result)) throw new Error('Formula result is not finite');
    return result;
}

// ---------------------------------------------------------------------------
// Rendering helpers
// ---------------------------------------------------------------------------

function hexToRgba(hex, alpha) {
    const clean = String(hex || '').replace('#', '');
    if (!/^[0-9a-fA-F]{3,8}$/.test(clean)) return `rgba(93, 81, 232, ${alpha})`;
    let r, g, b;
    if (clean.length === 3) {
        r = parseInt(clean[0] + clean[0], 16);
        g = parseInt(clean[1] + clean[1], 16);
        b = parseInt(clean[2] + clean[2], 16);
    } else {
        r = parseInt(clean.slice(0, 2), 16);
        g = parseInt(clean.slice(2, 4), 16);
        b = parseInt(clean.slice(4, 6), 16);
    }
    return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function destroyChart(key) {
    const chart = window.activeDashboardCharts[key];
    if (chart && typeof chart.destroy === 'function') {
        try { chart.destroy(); } catch (_) {}
    }
    delete window.activeDashboardCharts[key];
}

function showError(body, message) {
    body.innerHTML = `<div class="widget-state widget-error">
        <div class="widget-state-badge">!</div>
        <div class="widget-state-title">${escapeHtml(t('widget.loadError'))}</div>
        <div class="widget-state-text">${escapeHtml(message || t('widget.requestFailed'))}</div>
    </div>`;
}

function showEmpty(body, message = t('widget.noDataRange')) {
    body.innerHTML = `<div class="widget-state widget-empty">
        <div class="widget-state-title">${escapeHtml(message)}</div>
    </div>`;
}

function createChart(canvas, config, key) {
    if (typeof Chart === 'undefined') return null;
    destroyChart(key);
    const chart = new Chart(canvas, config);
    window.activeDashboardCharts[key] = chart;
    return chart;
}

function commonChartOptions(widget, unit, granularity, options = {}) {
    const lang = getLang();
    const showLegend = Boolean(widget.showLegend) && options.legend !== false;
    const cartesian = options.cartesian !== false;
    const txtColor = '#8e8ea1';
    const gridColor = widget.showGridlines ? 'rgba(142, 142, 161, 0.16)' : 'rgba(0, 0, 0, 0)';

    const scales = cartesian ? {
        x: {
            grid: { display: false },
            ticks: { color: txtColor, font: { family: 'monospace', size: 10 }, maxRotation: 0, autoSkip: true },
            title: widget.xAxisLabel
                ? { display: true, text: widget.xAxisLabel, color: txtColor, font: { size: 10 } }
                : { display: false }
        },
        y: {
            beginAtZero: true,
            grid: { color: gridColor },
            ticks: {
                color: txtColor,
                font: { family: 'monospace', size: 10 },
                callback: (value) => formatUnit(value, unit, { lang, compact: true })
            },
            title: widget.yAxisLabel
                ? { display: true, text: widget.yAxisLabel, color: txtColor, font: { size: 10 } }
                : { display: false }
        }
    } : {};

    return {
        responsive: true,
        maintainAspectRatio: false,
        interaction: { mode: options.cartesian === false ? 'nearest' : 'index', intersect: false },
        plugins: {
            legend: {
                display: showLegend,
                position: 'bottom',
                labels: { color: txtColor, boxWidth: 12, font: { family: 'monospace', size: 10 } }
            },
            tooltip: {
                callbacks: {
                    title: options.tooltipTitle || ((items) => {
                        const raw = items[0] && items[0].label;
                        return options.fullLabel ? options.fullLabel(raw) : raw;
                    }),
                    label: (ctx) => {
                        const label = ctx.dataset.label ? `${ctx.dataset.label}: ` : '';
                        const value = ctx.parsed && (ctx.parsed.y !== undefined ? ctx.parsed.y : ctx.parsed);
                        return `${label}${formatUnit(value, unit, { lang })}`;
                    }
                }
            }
        },
        scales
    };
}

function appendNote(body, note) {
    const text = String(note || '').trim();
    if (!text) return;
    const noteEl = document.createElement('div');
    noteEl.className = 'widget-note';
    noteEl.textContent = text;
    body.appendChild(noteEl);
}

function renderKpi(widget, body, response) {
    const metric = widget.metric || {};
    const unit = response.unit || metric.unit || widget.unit || 'count';
    const meta = response.meta || {};
    let value = response.value;

    if (value === undefined || value === null) {
        if (Array.isArray(response.series) && response.series.length > 0) {
            let sum = 0;
            let count = 0;
            response.series.forEach(series => {
                (series.points || []).forEach(pt => {
                    const n = Number(pt.value);
                    if (Number.isFinite(n)) { sum += n; count++; }
                });
            });
            value = count > 0 ? sum : null;
        }
    }

    if (value === null || value === undefined || meta.no_data) {
        showEmpty(body, t('widget.noDataRange'));
        return;
    }

    const lang = getLang();
    const formatted = formatUnit(value, unit, { lang });
    const extraBits = [];
    if (meta.users_on_current !== undefined && meta.users_on_current !== null) {
        extraBits.push(`${formatNumber(meta.users_on_current)} ${unit === 'users' ? t('widget.users') : ''}`.trim());
    }
    if (meta.total_users !== undefined && meta.total_users !== null) {
        extraBits.push(`${formatNumber(meta.total_users)} ${t('widget.total')}`);
    }

    body.innerHTML = `<div class="widget-kpi">
        <div class="widget-kpi-value" title="${escapeAttr(formatted)}">${escapeHtml(formatted)}</div>
        <div class="widget-kpi-meta">${escapeHtml(extraBits.join(' · '))}</div>
    </div>`;
    appendNote(body, meta.note || metric.note || widget.note);
}

function renderTimeseries(widget, body, response, granularity) {
    const metric = widget.metric || {};
    const unit = response.unit || metric.unit || widget.unit || 'count';
    const meta = response.meta || {};
    const seriesList = Array.isArray(response.series) ? response.series : [];

    if (seriesList.length === 0 || seriesList.every(s => !Array.isArray(s.points) || s.points.length === 0)) {
        showEmpty(body, t('widget.noDataRange'));
        return;
    }

    const palette = paletteFor(widget.colorPalette);
    const labels = [];
    const seen = new Set();
    seriesList.forEach(series => {
        (series.points || []).forEach(pt => {
            const bucket = String(pt.bucket);
            if (!seen.has(bucket)) { seen.add(bucket); labels.push(bucket); }
        });
    });

    const chartType = response.chart === 'bar' ? 'bar' : 'line';
    const datasets = seriesList.map((series, index) => {
        const color = palette.colors[index % palette.colors.length];
        const byBucket = new Map();
        (series.points || []).forEach(pt => byBucket.set(String(pt.bucket), pt.value));
        return {
            label: series.name || widget.title,
            data: labels.map(b => {
                const v = byBucket.get(b);
                return (v === null || v === undefined) ? null : Number(v);
            }),
            borderColor: color,
            backgroundColor: chartType === 'bar' ? hexToRgba(color, 0.72) : hexToRgba(color, 0.14),
            borderWidth: 2,
            tension: 0.32,
            fill: chartType === 'line' && seriesList.length === 1,
            pointRadius: 2,
            pointHoverRadius: 4,
            spanGaps: true
        };
    });

    const canvas = document.createElement('canvas');
    const chartWrap = document.createElement('div');
    chartWrap.className = 'widget-chart-wrap';
    chartWrap.appendChild(canvas);
    body.appendChild(chartWrap);

    const lang = getLang();
    const shortLabels = labels.map(b => formatBucketLabel(b, granularity || response.granularity, lang));
    const options = commonChartOptions(widget, unit, granularity, {
        tooltipTitle: (items) => {
            const item = items && items[0];
            if (!item) return '';
            return formatBucketFull(labels[item.dataIndex] || '', granularity || response.granularity, lang);
        }
    });
    createChart(canvas, {
        type: chartType,
        data: { labels: shortLabels, datasets },
        options
    }, `chart-${widget._domId || Math.random().toString(36).slice(2)}`);
    appendNote(body, meta.note || metric.note || widget.note);
}

function renderDistributionChart(widget, body, response) {
    const metric = widget.metric || {};
    const unit = response.unit || metric.unit || widget.unit || 'count';
    const meta = response.meta || {};
    const rows = Array.isArray(response.rows) ? response.rows : [];
    if (rows.length === 0) {
        showEmpty(body, t('widget.noDataRange'));
        return;
    }

    const lang = getLang();
    const useUsers = response.unit === 'users' || (metric.query && metric.query.unique_users);
    const labels = rows.map(r => String(r.name === undefined || r.name === null || r.name === '' ? t('common.unknown') : r.name));
    const values = rows.map(r => {
        if (useUsers && r.unique_users !== undefined && r.unique_users !== null) return Number(r.unique_users);
        return Number(r.count) || 0;
    });
    const palette = paletteFor(widget.colorPalette);
    const bg = values.map((_, i) => hexToRgba(palette.colors[i % palette.colors.length], 0.82));
    const borders = values.map((_, i) => palette.colors[i % palette.colors.length]);

    const chart = (widget.engine === CATALOG_ENGINE && widget.chart) || response.chart || metric.chart || widget.chart || 'bar';
    let type = 'bar';
    let indexAxis;
    if (chart === 'pie' || chart === 'doughnut') type = chart;
    else if (chart === 'horizontal_bar') { type = 'bar'; indexAxis = 'y'; }

    const canvas = document.createElement('canvas');
    const chartWrap = document.createElement('div');
    chartWrap.className = 'widget-chart-wrap';
    chartWrap.appendChild(canvas);
    body.appendChild(chartWrap);

    const isCircular = type === 'pie' || type === 'doughnut';
    const options = commonChartOptions(widget, unit, 'day', {
        cartesian: !isCircular,
        legend: isCircular
    });
    if (indexAxis === 'y') {
        options.indexAxis = 'y';
        options.scales = {
            x: {
                beginAtZero: true,
                grid: { color: widget.showGridlines ? 'rgba(142,142,161,0.16)' : 'rgba(0,0,0,0)' },
                ticks: { color: '#8e8ea1', font: { family: 'monospace', size: 10 } },
                title: widget.xAxisLabel ? { display: true, text: widget.xAxisLabel, color: '#8e8ea1', font: { size: 10 } } : { display: false }
            },
            y: {
                grid: { display: false },
                ticks: { color: '#8e8ea1', font: { family: 'monospace', size: 10 } },
                title: widget.yAxisLabel ? { display: true, text: widget.yAxisLabel, color: '#8e8ea1', font: { size: 10 } } : { display: false }
            }
        };
        options.plugins.tooltip.callbacks.label = (ctx) => {
            const row = rows[ctx.dataIndex] || {};
            const rawValue = values[ctx.dataIndex];
            const pct = row.percent !== undefined && row.percent !== null ? ` (${formatPercent(row.percent)})` : '';
            return `${formatUnit(rawValue, useUsers ? 'users' : unit, { lang })}${pct}`;
        };
    } else if (isCircular) {
        options.plugins.tooltip.callbacks.label = (ctx) => {
            const row = rows[ctx.dataIndex] || {};
            const rawValue = values[ctx.dataIndex];
            const pct = row.percent !== undefined && row.percent !== null ? ` (${formatPercent(row.percent)})` : '';
            return `${ctx.label}: ${formatUnit(rawValue, useUsers ? 'users' : unit, { lang })}${pct}`;
        };
    }

    createChart(canvas, {
        type,
        data: {
            labels,
            datasets: [{
                label: widget.title,
                data: values,
                backgroundColor: isCircular ? bg : bg,
                borderColor: borders,
                borderWidth: isCircular ? 2 : 0,
                borderRadius: type === 'bar' ? 6 : 0
            }]
        },
        options
    }, `chart-${widget._domId || Math.random().toString(36).slice(2)}`);
    appendNote(body, meta.note || metric.note || widget.note);
}

function renderTable(widget, body, response, rows, columns, emptyMessage = t('common.noData')) {
    if (!Array.isArray(rows) || rows.length === 0) {
        showEmpty(body, emptyMessage);
        return;
    }
    const wrap = document.createElement('div');
    wrap.className = 'widget-table-wrap';
    const table = document.createElement('table');
    table.className = 'data-table widget-table';

    const thead = document.createElement('thead');
    const headRow = document.createElement('tr');
    columns.forEach(col => {
        const th = document.createElement('th');
        th.textContent = col.label;
        if (col.align) th.style.textAlign = col.align;
        headRow.appendChild(th);
    });
    thead.appendChild(headRow);
    table.appendChild(thead);

    const tbody = document.createElement('tbody');
    rows.forEach((row, idx) => {
        const tr = document.createElement('tr');
        columns.forEach(col => {
            const td = document.createElement('td');
            const text = col.render ? col.render(row, idx) : (row[col.key] === undefined || row[col.key] === null ? '—' : String(row[col.key]));
            td.textContent = text;
            if (col.align) td.style.textAlign = col.align;
            if (col.mono) td.classList.add('mono');
            tr.appendChild(td);
        });
        tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    wrap.appendChild(table);
    body.appendChild(wrap);

    const meta = response.meta || {};
    const metric = widget.metric || {};
    appendNote(body, meta.note || metric.note || widget.note);
}

function renderDistributionTable(widget, body, response) {
    const rows = Array.isArray(response.rows) ? response.rows : [];
    const metric = widget.metric || {};
    const useUsers = response.unit === 'users' || (metric.query && metric.query.unique_users);
    const unit = useUsers ? 'users' : (response.unit || metric.unit || widget.unit || 'count');
    const lang = getLang();
    renderTable(widget, body, response, rows, [
        { label: t('widget.colName'), key: 'name', render: (r) => r.name === '' || r.name === null || r.name === undefined ? t('common.unknown') : String(r.name) },
        {
            label: t('widget.colValue'),
            align: 'right',
            mono: true,
            render: (r) => {
                const value = useUsers && r.unique_users !== undefined && r.unique_users !== null ? r.unique_users : r.count;
                return formatUnit(value, unit, { lang });
            }
        },
        {
            label: t('widget.colShare'),
            align: 'right',
            mono: true,
            render: (r) => formatPercent(r.percent)
        }
    ], t('widget.noBreakdown'));
}

function renderRetentionTable(widget, body, response) {
    const rows = Array.isArray(response.rows) ? response.rows : [];
    renderTable(widget, body, response, rows, [
        { label: t('widget.colPeriod'), render: (r) => String(r.label || r.name || '') },
        { label: t('widget.colReturned'), align: 'right', mono: true, render: (r) => formatNumber(r.count) },
        { label: t('widget.colCohort'), align: 'right', mono: true, render: (r) => formatNumber(r.total) },
        { label: t('widget.colRate'), align: 'right', mono: true, render: (r) => formatPercent(r.percent) }
    ], t('widget.noRetention'));
}

function renderStatsTable(widget, body, response) {
    const rows = Array.isArray(response.rows) ? response.rows : [];
    const metric = widget.metric || {};
    const unit = response.unit || metric.unit || widget.unit || 'count';
    renderTable(widget, body, response, rows, [
        { label: t('widget.colMetric'), render: (r) => String(r.name || '') },
        { label: t('widget.colValue'), align: 'right', mono: true, render: (r) => formatUnit(r.value, unit, { lang: getLang() }) }
    ], t('widget.noNumeric'));
}

function renderFunnel(widget, body, response) {
    const steps = Array.isArray(response.funnel) ? response.funnel : [];
    const meta = response.meta || {};
    if (steps.length === 0 || meta.no_data) {
        showEmpty(body, t('widget.noFunnel'));
        return;
    }
    const palette = paletteFor(widget.colorPalette);
    const firstCount = Number(steps[0].count) || 0;
    const wrap = document.createElement('div');
    wrap.className = 'widget-funnel';

    steps.forEach((step, index) => {
        const count = Number(step.count) || 0;
        const percent = step.percent !== undefined && step.percent !== null
            ? Number(step.percent)
            : (firstCount > 0 ? (count / firstCount) * 100 : 0);
        const safePercent = Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0));
        const color = palette.colors[index % palette.colors.length];

        const row = document.createElement('div');
        row.className = 'funnel-row';
        row.innerHTML = `
            <div class="funnel-row-head">
                <span class="funnel-step-name">${escapeHtml(step.step || step.label || `${t('widget.step')} ${index + 1}`)}</span>
                <span class="funnel-step-value">${escapeHtml(formatNumber(count))} · ${escapeHtml(formatPercent(percent))}</span>
            </div>
            <div class="funnel-bar-track">
                <div class="funnel-bar-fill" style="width:${safePercent}%;background:${escapeAttr(color)};"></div>
            </div>
        `;
        wrap.appendChild(row);
    });
    body.appendChild(wrap);
    appendNote(body, meta.note || (widget.metric && widget.metric.note) || widget.note);
}

function renderMetricBody(widget, body, response, range) {
    body.innerHTML = '';
    if (!response || typeof response !== 'object') {
        showEmpty(body);
        return;
    }
    const metric = widget.metric || {};
    const kind = response.kind || metric.kind || widget.kind || '';
    const widgetChart = (widget.engine === CATALOG_ENGINE && widget.chart) || metric.chart || widget.chart || '';
    const chart = kind === 'kpi' ? 'kpi' : (widgetChart || response.chart || '');
    const granularity = (range && range.granularity) || response.granularity || 'day';
    const meta = response.meta || {};
    const rows = Array.isArray(response.rows) ? response.rows : null;
    const series = Array.isArray(response.series) ? response.series : null;
    const funnel = Array.isArray(response.funnel) ? response.funnel : null;

    // KPI cards win over everything else, using the value or the series sum.
    if (chart === 'kpi' || kind === 'kpi') {
        renderKpi(widget, body, response);
        return;
    }
    if (kind === 'funnel' || funnel) {
        renderFunnel(widget, body, response);
        return;
    }
    if (kind === 'stats') {
        if (meta.no_data) { showEmpty(body, t('widget.noNumeric')); return; }
        renderStatsTable(widget, body, response);
        return;
    }
    if (kind === 'retention' || (rows && rows.length > 0 && rows[0] && rows[0].total !== undefined && rows[0].percent !== undefined)) {
        if (meta.no_data) { showEmpty(body, t('widget.noRetention')); return; }
        renderRetentionTable(widget, body, response);
        return;
    }
    if (series && series.length > 0) {
        renderTimeseries(widget, body, response, granularity);
        return;
    }
    if (rows && rows.length > 0) {
        if (chart === 'table' || kind === 'table') {
            if (rows[0] && rows[0].count === undefined && rows[0].value !== undefined) {
                renderStatsTable(widget, body, response);
            } else {
                renderDistributionTable(widget, body, response);
            }
        } else {
            renderDistributionChart(widget, body, response);
        }
        return;
    }

    if (response.value !== undefined || response.value === null) {
        renderKpi(widget, body, response);
        return;
    }
    showEmpty(body);
}

function renderMetricResponse(widget, body, response, range) {
    renderMetricBody(widget, body, response, range);
    if (response && response.meta && response.meta.incomplete) {
        appendNote(body, t('widget.incomplete'));
    }
}

// ---------------------------------------------------------------------------
// Legacy widget rendering
// ---------------------------------------------------------------------------

async function renderLegacyWidget(widget, body, domId) {
    const res = await api('/api/dashboard/query', {
        method: 'POST',
        body: JSON.stringify({
            project_id: widget.projectId,
            table: widget.table,
            metric: widget.metric,
            dimension: widget.dimension,
            filters: widget.filters
        })
    });
    if (res.status !== 200) {
        showError(body, res.error || t('widget.requestFailed'));
        return;
    }
    let rawData = Array.isArray(res.data) ? res.data : [];

    if (widget.formula && widget.formula.trim() !== '') {
        try {
            rawData = rawData.map(item => ({
                ...item,
                count: evaluateFormula(widget.formula, Number(item.count))
            }));
        } catch (err) {
            console.error('Formula error', err);
        }
    }

    body.innerHTML = '';
    if (widget.chartType === 'kpi') {
        const total = rawData.reduce((acc, curr) => acc + (Number(curr.count) || 0), 0);
        renderKpi(widget, body, { value: total, unit: widget.metric === 'unique_users' ? 'users' : 'count', meta: {} });
        return;
    }
    if (rawData.length === 0) {
        showEmpty(body);
        return;
    }

    const palette = paletteFor(widget.colorPalette);
    const labels = rawData.map(item => String(item.name === undefined ? '' : item.name));
    const values = rawData.map(item => Number(item.count) || 0);
    const bg = values.map((_, i) => hexToRgba(palette.colors[i % palette.colors.length], 0.82));
    const borders = values.map((_, i) => palette.colors[i % palette.colors.length]);
    const unit = widget.metric === 'unique_users' ? 'users' : 'count';
    const type = widget.chartType || 'bar';

    const canvas = document.createElement('canvas');
    const chartWrap = document.createElement('div');
    chartWrap.className = 'widget-chart-wrap';
    chartWrap.appendChild(canvas);
    body.appendChild(chartWrap);

    const isCircular = ['pie', 'doughnut', 'polarArea', 'radar'].includes(type);
    const options = commonChartOptions(widget, unit, 'day', { cartesian: !isCircular });
    if (type === 'line') {
        options.scales.y.ticks.callback = (value) => formatUnit(value, unit, { lang: getLang(), compact: true });
    }

    createChart(canvas, {
        type,
        data: {
            labels,
            datasets: [{
                label: widget.title,
                data: values,
                backgroundColor: type === 'line' ? hexToRgba(palette.colors[0], 0.14) : bg,
                borderColor: type === 'line' ? palette.colors[0] : borders,
                borderWidth: 2,
                tension: 0.32,
                fill: type === 'line',
                pointRadius: 2
            }]
        },
        options
    }, `chart-${domId}`);
}

// ---------------------------------------------------------------------------
// Card construction
// ---------------------------------------------------------------------------

export async function buildWidgetDOM({ w, idx, grid, callbacks }) {
    const {
        editWidget, editJsonWidget, duplicateWidget, deleteWidget,
        swapWidgets, saveState, renderAllWidgets, getRange
    } = callbacks;

    setFormatLang(getLang());
    const widget = normalizeWidget(w, w && w.projectId) || w;
    if (!widget) return;
    const domId = `dw-${idx}-${Math.random().toString(36).slice(2, 8)}`;
    widget._domId = domId;
    const isCatalog = widget.engine === CATALOG_ENGINE;

    const widthSpan = Math.max(1, Math.min(4, parseInt(widget.widthSpan || '2', 10) || 2));
    const heightSpan = ['small', 'medium', 'large'].includes(widget.heightSpan) ? widget.heightSpan : 'medium';
    const preset = widget.presetId ? getPreset(widget.presetId) : null;
    const badge = preset ? preset.badge : (widget.engine === WIDGET_ENGINE || isCatalog ? t('widget.badgeMetric') : t('widget.badgeClassic'));
    const description = widget.engine === WIDGET_ENGINE
        ? (widget.metric && widget.metric.description) || (preset && preset.description) || ''
        : isCatalog
            ? (widget.description || '')
            : (widget.formula ? `${t('widget.formulaPrefix')}: ${widget.formula}` : t('widget.classicQuery'));
    const titleText = widget.title || (isCatalog ? widget.metricId : '') || t('common.untitled');

    const card = document.createElement('div');
    card.className = `card builder-card widget-card widget-h-${heightSpan}`;
    card.dataset.index = String(idx);
    card.style.setProperty('--span', String(widthSpan * 3));

    card.innerHTML = `
        <div class="widget-header">
            <div class="widget-header-left">
                <span class="widget-drag" title="${escapeAttr(t('widget.dragToReorder'))}" aria-hidden="true">⋮⋮</span>
                <div class="widget-title-wrap">
                    <span class="widget-title">${escapeHtml(titleText)}</span>
                    <span class="widget-badge">${escapeHtml(badge || t('picker.badgeWidget'))}</span>
                    ${description ? `<span class="widget-info" title="${escapeAttr(description)}" aria-label="${escapeAttr(description)}">i</span>` : ''}
                </div>
            </div>
            <div class="widget-actions">
                <button type="button" class="btn-icon widget-action" data-action="edit" title="${escapeAttr(t('widget.edit'))}" aria-label="${escapeAttr(t('widget.edit'))}">✎</button>
                <button type="button" class="btn-icon widget-action" data-action="duplicate" title="${escapeAttr(t('widget.duplicate'))}" aria-label="${escapeAttr(t('widget.duplicate'))}">⧉</button>
                <button type="button" class="btn-icon widget-action" data-action="json" title="${escapeAttr(t('widget.json'))}" aria-label="${escapeAttr(t('widget.json'))}">{ }</button>
                <button type="button" class="btn-icon btn-danger-icon widget-action" data-action="delete" title="${escapeAttr(t('widget.delete'))}" aria-label="${escapeAttr(t('widget.delete'))}">✕</button>
            </div>
        </div>
        <div class="widget-body" id="${domId}-body">
            <div class="widget-loading"><span class="spinner"></span></div>
        </div>
        <div class="resize-handle" id="${domId}-resize" title="${escapeAttr(t('widget.resize'))}"></div>
    `;

    grid.appendChild(card);

    const body = card.querySelector(`#${domId}-body`);
    const dragHandle = card.querySelector('.widget-drag');
    const resizer = card.querySelector(`#${domId}-resize`);

    // Drag and drop reorder via the handle only, so buttons stay clickable.
    dragHandle.draggable = true;
    dragHandle.addEventListener('dragstart', (e) => {
        e.dataTransfer.setData('text/plain', String(idx));
        e.dataTransfer.effectAllowed = 'move';
        card.classList.add('dragging');
    });
    card.addEventListener('dragend', () => {
        card.classList.remove('dragging');
    });
    card.addEventListener('dragover', (e) => {
        e.preventDefault();
        card.classList.add('drag-over');
    });
    card.addEventListener('dragleave', () => {
        card.classList.remove('drag-over');
    });
    card.addEventListener('drop', async (e) => {
        e.preventDefault();
        card.classList.remove('drag-over');
        const fromIdx = parseInt(e.dataTransfer.getData('text/plain'), 10);
        if (!Number.isNaN(fromIdx) && fromIdx !== idx && typeof swapWidgets === 'function') {
            await swapWidgets(fromIdx, idx);
        }
    });

    // Pointer resize with snapped column spans.
    resizer.addEventListener('mousedown', (e) => {
        e.preventDefault();
        e.stopPropagation();
        const startX = e.clientX;
        const startY = e.clientY;
        const startWidthPx = card.offsetWidth;
        const startHeightPx = card.offsetHeight;
        const gridWidth = grid.clientWidth || 1200;
        const startSpan = widthSpan;
        let newSpan = startSpan;
        let newHeight = heightSpan;

        document.body.classList.add('widget-resizing');

        const onMouseMove = (moveEvent) => {
            const dx = moveEvent.clientX - startX;
            const dy = moveEvent.clientY - startY;
            const totalWidth = Math.max(120, startWidthPx + dx);
            newSpan = Math.max(1, Math.min(4, Math.round((totalWidth / gridWidth) * 4)));
            const totalHeight = startHeightPx + dy;
            newHeight = totalHeight < 250 ? 'small' : totalHeight > 420 ? 'large' : 'medium';
            card.style.setProperty('--span', String(newSpan * 3));
            card.classList.remove('widget-h-small', 'widget-h-medium', 'widget-h-large');
            card.classList.add(`widget-h-${newHeight}`);
        };

        const onMouseUp = async () => {
            document.removeEventListener('mousemove', onMouseMove);
            document.removeEventListener('mouseup', onMouseUp);
            document.body.classList.remove('widget-resizing');
            if (newSpan !== startSpan || newHeight !== heightSpan) {
                widget.widthSpan = String(newSpan);
                widget.heightSpan = newHeight;
                if (callbacks.widgets && callbacks.widgets[idx]) {
                    callbacks.widgets[idx].widthSpan = String(newSpan);
                    callbacks.widgets[idx].heightSpan = newHeight;
                }
                if (typeof saveState === 'function') saveState();
                if (typeof renderAllWidgets === 'function') await renderAllWidgets();
            }
        };

        document.addEventListener('mousemove', onMouseMove);
        document.addEventListener('mouseup', onMouseUp);
    });

    card.querySelector('[data-action="edit"]').onclick = () => editWidget(idx);
    card.querySelector('[data-action="duplicate"]').onclick = () => {
        if (typeof duplicateWidget === 'function') duplicateWidget(idx);
    };
    card.querySelector('[data-action="json"]').onclick = () => editJsonWidget(idx);
    card.querySelector('[data-action="delete"]').onclick = () => deleteWidget(idx);

    try {
        if (widget.engine === WIDGET_ENGINE || isCatalog) {
            const range = typeof getRange === 'function' ? getRange() : {};
            const payload = buildMetricRequest(widget, range);
            if (!payload) {
                showError(body, t('widget.missingProject'));
                return;
            }
            const res = await api('/api/dashboard/metric', {
                method: 'POST',
                body: JSON.stringify(payload)
            });
            if (!card.isConnected) return;
            if (res.status !== 200) {
                showError(body, res.error || `${t('widget.requestFailed')} (${res.status})`);
                return;
            }
            if (isCatalog && res.data) {
                if (!widget.title && res.data.title) {
                    const titleEl = card.querySelector('.widget-title');
                    if (titleEl) titleEl.textContent = res.data.title;
                }
                if (!widget.description && res.data.description) {
                    const wrap = card.querySelector('.widget-title-wrap');
                    const badgeEl = card.querySelector('.widget-badge');
                    if (wrap && badgeEl) {
                        const info = document.createElement('span');
                        info.className = 'widget-info';
                        info.textContent = 'i';
                        info.title = res.data.description;
                        info.setAttribute('aria-label', res.data.description);
                        wrap.appendChild(info);
                    }
                }
            }
            renderMetricResponse(widget, body, res.data, range);
        } else {
            await renderLegacyWidget(widget, body, domId);
        }
    } catch (err) {
        console.error('Failed to render widget', err);
        showError(body, err && err.message ? err.message : t('widget.renderError'));
    }
}

export function destroyAllWidgetCharts() {
    Object.keys(window.activeDashboardCharts || {}).forEach(destroyChart);
}
