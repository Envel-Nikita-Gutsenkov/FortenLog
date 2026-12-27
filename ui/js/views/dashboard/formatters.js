// Pure formatting helpers for the analytics dashboard.
// Supports Russian and English output and is dependency-free so it can be
// unit-tested in Node with `tests/frontend/formatters.test.mjs`.

const NBSP = '\u00A0';

let currentLang = 'ru';

export function setFormatLang(lang) {
    currentLang = String(lang || 'ru').toLowerCase().startsWith('en') ? 'en' : 'ru';
}

export function getFormatLang() {
    return currentLang;
}

export const BYTE_UNITS = {
    ru: ['Б', 'КБ', 'МБ', 'ГБ', 'ТБ'],
    en: ['B', 'KB', 'MB', 'GB', 'TB'],
};

const TEXT = {
    ru: {
        noData: 'Нет данных',
        sec: 'с',
        min: 'мин',
        hour: 'ч',
        thousand: 'тыс.',
        million: 'млн',
        week: 'нед.',
        months: ['янв', 'фев', 'мар', 'апр', 'май', 'июн', 'июл', 'авг', 'сен', 'окт', 'ноя', 'дек'],
    },
    en: {
        noData: 'No data',
        sec: 's',
        min: 'min',
        hour: 'h',
        thousand: 'K',
        million: 'M',
        week: 'wk',
        months: ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'],
    },
};

function langOf(lang) {
    if (lang) return String(lang).toLowerCase().startsWith('en') ? 'en' : 'ru';
    return currentLang;
}

export function isNoData(value) {
    return value === null || value === undefined || (typeof value === 'number' && !Number.isFinite(value));
}

export function formatNumber(value, decimals = 0) {
    const n = Number(value);
    if (!Number.isFinite(n)) return TEXT[langOf()].noData;
    const safeDecimals = Math.max(0, Math.min(4, Math.trunc(decimals)));
    const rounded = safeDecimals > 0 ? n.toFixed(safeDecimals) : String(Math.round(n));
    const negative = rounded.startsWith('-');
    const unsigned = negative ? rounded.slice(1) : rounded;
    const [intPart, fracPart] = unsigned.split('.');
    const grouped = intPart.replace(/\B(?=(\d{3})+(?!\d))/g, NBSP);
    const frac = fracPart !== undefined ? ',' + fracPart : '';
    return (negative ? '-' : '') + grouped + frac;
}

export function formatPercent(value, decimals = 1) {
    const n = Number(value);
    if (!Number.isFinite(n)) return TEXT[langOf()].noData;
    const clamped = Math.min(100, Math.max(0, n));
    const rounded = Math.abs(clamped - Math.round(clamped)) < 1e-9
        ? String(Math.round(clamped))
        : clamped.toFixed(Math.max(0, Math.min(2, decimals))).replace(/0+$/, '').replace(/\.$/, '');
    return rounded.replace('.', ',') + '%';
}

export function formatBytes(value, lang) {
    const l = langOf(lang);
    const n = Number(value);
    if (!Number.isFinite(n)) return TEXT[l].noData;
    const units = BYTE_UNITS[l];
    if (n <= 0) return '0' + NBSP + units[0];
    let v = n;
    let idx = 0;
    while (v >= 1024 && idx < units.length - 1) {
        v /= 1024;
        idx += 1;
    }
    const decimals = idx === 0 ? 0 : v >= 100 ? 0 : v >= 10 ? 1 : 2;
    const text = formatNumber(v, decimals).replace(/(,\d*?)0+$/, '$1').replace(/,$/, '');
    return text + NBSP + units[idx];
}

export function formatBytesPerSec(value, lang) {
    const l = langOf(lang);
    if (isNoData(value)) return TEXT[l].noData;
    return formatBytes(value, l) + '/' + TEXT[l].sec;
}

export function formatDuration(value, lang) {
    const l = langOf(lang);
    const n = Number(value);
    if (!Number.isFinite(n) || n < 0) return TEXT[l].noData;
    const t = TEXT[l];
    if (n < 60) {
        const rounded = n < 10 ? Math.round(n * 10) / 10 : Math.round(n);
        return formatNumber(rounded, Number.isInteger(rounded) ? 0 : 1) + NBSP + t.sec;
    }
    if (n < 3600) {
        const mins = Math.floor(n / 60);
        const secs = Math.round(n % 60);
        if (secs === 0) return mins + NBSP + t.min;
        return mins + NBSP + t.min + ' ' + secs + NBSP + t.sec;
    }
    const hours = Math.floor(n / 3600);
    const mins = Math.round((n % 3600) / 60);
    if (mins === 0) return hours + NBSP + t.hour;
    return hours + NBSP + t.hour + ' ' + mins + NBSP + t.min;
}

export function formatCompact(value, lang) {
    const l = langOf(lang);
    const n = Number(value);
    if (!Number.isFinite(n)) return TEXT[l].noData;
    const abs = Math.abs(n);
    if (abs >= 1_000_000) return formatNumber(n / 1_000_000, 1) + NBSP + TEXT[l].million;
    if (abs >= 1_000) return formatNumber(n / 1_000, 1) + NBSP + TEXT[l].thousand;
    return formatNumber(n, Math.abs(n - Math.round(n)) < 1e-9 ? 0 : 1);
}

/** Formats a value according to the metric unit returned by the backend. */
export function formatUnit(value, unit, options = {}) {
    const l = langOf(options.lang);
    if (isNoData(value)) return TEXT[l].noData;
    switch (unit) {
        case 'bytes':
            return formatBytes(value, l);
        case 'bytes_per_sec':
            return formatBytesPerSec(value, l);
        case 'seconds':
            return formatDuration(value, l);
        case 'percent':
            return formatPercent(value);
        case 'ratio':
            return formatNumber(value, 2);
        case 'users':
        case 'count':
        default:
            if (options.compact) return formatCompact(value, l);
            return formatNumber(value, 0);
    }
}

/** Formats a backend bucket key (YYYY-MM-DD, YYYY-Www, YYYY-MM) into a short label. */
export function formatBucketLabel(bucket, granularity = 'day', lang) {
    const l = langOf(lang);
    const raw = String(bucket || '');
    if (!raw) return '';
    if (granularity === 'month' || /^\d{4}-\d{2}$/.test(raw)) {
        const [y, m] = raw.split('-');
        const idx = Number(m) - 1;
        if (idx >= 0 && idx < 12) return TEXT[l].months[idx] + NBSP + y;
        return raw;
    }
    if (granularity === 'week' || /^\d{4}-W\d{1,2}$/.test(raw)) {
        const parts = raw.split('-W');
        if (parts.length === 2) return TEXT[l].week + ' ' + parts[1];
        return raw;
    }
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(raw);
    if (match) return `${match[3]}.${match[2]}.${match[1].slice(2)}`;
    return raw;
}

/** Human-readable full bucket label for tooltips. */
export function formatBucketFull(bucket, granularity = 'day', lang) {
    const l = langOf(lang);
    const raw = String(bucket || '');
    if (!raw) return '';
    if (granularity === 'month' || /^\d{4}-\d{2}$/.test(raw)) {
        const [y, m] = raw.split('-');
        const idx = Number(m) - 1;
        if (idx >= 0 && idx < 12) return TEXT[l].months[idx] + ' ' + y;
    }
    if (granularity === 'week' || /^\d{4}-W\d{1,2}$/.test(raw)) {
        const parts = raw.split('-W');
        if (parts.length === 2) {
            return l === 'en' ? 'Week ' + parts[1] + ' ' + parts[0] : 'Неделя ' + parts[1] + ' ' + parts[0];
        }
    }
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(raw);
    if (match) return `${match[3]}.${match[2]}.${match[1]}`;
    return raw;
}

export function formatMetricValue(value, unit, options = {}) {
    return formatUnit(value, unit, options);
}
