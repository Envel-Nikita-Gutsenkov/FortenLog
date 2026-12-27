import { api } from '../api.js';
import { store } from '../store.js';
import { WorldMap } from '../components.js';
import { escapeHtml, escapeAttr } from '../utils.js';
import { getLang } from './dashboard/i18n.js';

const state = {
    projectId: '',
    range: '30d',
    from: '',
    to: '',
    os: '',
    version: '',
    sortKey: 'users',
    sortDir: 'desc',
    data: null,
    queryKey: '',
    lastFetchAt: 0,
    loading: false
};

function isRu() {
    return getLang() === 'ru';
}

function L(ruText, enText) {
    return isRu() ? ruText : enText;
}

function isoDate(d) {
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
}

function rangeDates(rangeKey) {
    if (rangeKey === 'all' || rangeKey === 'custom') return { from: '', to: '' };
    const days = rangeKey === '7d' ? 7 : rangeKey === '90d' ? 90 : 30;
    const to = new Date();
    const from = new Date();
    from.setDate(from.getDate() - (days - 1));
    return { from: isoDate(from), to: isoDate(to) };
}

function currentQueryKey() {
    return [state.projectId, state.range, state.from, state.to, state.os, state.version].join('|');
}

export function renderAnalytics(container) {
    const projectId = store.currentProjectId;
    if (!projectId || projectId === 'all' || projectId === 'none') {
        renderProjectGate(container);
        return;
    }

    if (state.projectId !== projectId) {
        state.projectId = projectId;
        state.data = null;
        state.queryKey = '';
        state.lastFetchAt = 0;
        state.loading = false;
        state.os = '';
        state.version = '';
    }

    const stats = state.data || store.stats || {};
    const project = store.projects.find(p => p.id === projectId);
    const projectName = project ? project.name : 'Project';
    const softwareVersion = (store.systemSettings && store.systemSettings._software_version) || 'CORE';

    renderView(container, projectName, softwareVersion, stats);

    const queryKey = currentQueryKey();
    const stale = !state.data || state.queryKey !== queryKey ||
        (Date.now() - state.lastFetchAt > 15000);
    if (stale && !state.loading) {
        fetchStats(container, queryKey);
    }
}

async function fetchStats(container, queryKey) {
    state.loading = true;
    const params = new URLSearchParams({ project_id: state.projectId });
    if (state.from) params.set('from', state.from);
    if (state.to) params.set('to', state.to);
    if (state.os) params.set('os', state.os);
    if (state.version) params.set('version', state.version);
    try {
        const res = await api(`/api/dashboard/stats?${params.toString()}`);
        if (res && res.status >= 200 && res.status < 300 && res.data) {
            state.data = res.data;
            state.queryKey = queryKey;
            state.lastFetchAt = Date.now();
        }
    } catch (_) {
        // keep previous data; the view remains usable
    } finally {
        state.loading = false;
    }
    if (state.projectId !== store.currentProjectId) return;
    if (container && container.isConnected) {
        const project = store.projects.find(p => p.id === state.projectId);
        const projectName = project ? project.name : 'Project';
        const softwareVersion = (store.systemSettings && store.systemSettings._software_version) || 'CORE';
        renderView(container, projectName, softwareVersion, state.data || store.stats || {});
    }
}

function renderProjectGate(container) {
    const projects = Array.isArray(store.projects) ? store.projects : [];
    container.innerHTML = `
        <div class="analytics-view">
            <div class="analytics-head">
                <div>
                    <h1 class="analytics-title">${L('Аналитика и инсайты', 'Analytics & Insights')}</h1>
                    <p class="analytics-subtitle">${L('Аналитика доступна по проектам. Выбери проект, чтобы посмотреть его телеметрию.', 'Analytics are available per project. Pick a project to inspect its telemetry.')}</p>
                </div>
            </div>
            <div class="analytics-gate">
                ${projects.length === 0 ? `
                    <div class="analytics-empty-state">
                        <div class="analytics-empty-title">${L('Нет проектов', 'No projects available')}</div>
                        <div class="analytics-empty-text">${L('Сначала создай проект, чтобы начать собирать телеметрию.', 'Create a project first to start collecting telemetry.')}</div>
                    </div>
                ` : `
                    <div class="analytics-gate-hint">${L('Выбери проект:', 'Select a project:')}</div>
                    <div class="analytics-project-grid">
                        ${projects.map(p => `
                            <button type="button" class="analytics-project-card" data-project-id="${escapeAttr(p.id)}">
                                <span class="analytics-project-name">${escapeHtml(p.name || p.id)}</span>
                                <span class="analytics-project-open">${L('Открыть аналитику →', 'Open analytics →')}</span>
                            </button>
                        `).join('')}
                    </div>
                `}
            </div>
        </div>
    `;

    container.querySelectorAll('.analytics-project-card').forEach(btn => {
        btn.addEventListener('click', () => {
            if (typeof window.switchProject === 'function') {
                window.switchProject(btn.dataset.projectId);
            }
        });
    });
}

function normalizeDistribution(data) {
    if (!Array.isArray(data)) return [];
    return data
        .map(item => ({
            name: String(item && item.name !== undefined && item.name !== null ? item.name : '').trim() || 'Unknown',
            count: Number(item && item.count) || 0
        }))
        .filter(item => item.count > 0);
}

function formatShare(count, total) {
    if (!total || total <= 0) return '0%';
    const pct = (count / total) * 100;
    if (pct >= 10) return `${Math.round(pct)}%`;
    if (pct >= 1) return `${pct.toFixed(1)}%`;
    return `${pct.toFixed(2)}%`;
}

function labelBrowser(name) {
    return String(name || '').toLowerCase() === 'electron'
        ? L('Electron (десктоп-приложение)', 'Electron (desktop app)')
        : name;
}

function renderView(container, projectName, softwareVersion, stats) {
    const osData = normalizeDistribution(stats.os_distribution);
    const browserData = normalizeDistribution(stats.browser_distribution);
    const regionData = normalizeDistribution(stats.region_distribution);
    const events = normalizeDistribution(stats.custom_events);
    const releases = Array.isArray(stats.releases) ? stats.releases : [];
    const totalEvents = events.reduce((sum, item) => sum + item.count, 0);
    const filterOptions = stats.filter_options || {};
    const osOptions = Array.isArray(filterOptions.os) ? filterOptions.os : [];
    const versionOptions = Array.isArray(filterOptions.versions) ? filterOptions.versions : [];
    const dataRange = stats.data_range || {};

    container.innerHTML = `
        <div class="analytics-view">
            <div class="analytics-head">
                <div>
                    <h1 class="analytics-title">${L('Аналитика и инсайты', 'Analytics & Insights')}</h1>
                    <p class="analytics-subtitle">
                        ${L('Телеметрия проекта', 'Telemetry for')} <b>${escapeHtml(projectName)}</b>
                    </p>
                </div>
                <div class="analytics-head-badges">
                    <span class="tag-badge analytics-badge-live">● ${L('ТЕЛЕМЕТРИЯ АКТИВНА', 'TELEMETRY ACTIVE')}</span>
                    <span class="tag-badge analytics-badge-version">v${escapeHtml(softwareVersion)}</span>
                </div>
            </div>

            <div class="analytics-filters card">
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="analytics-range">${L('Период', 'Period')}</label>
                    <select id="analytics-range" class="search-input builder-select">
                        <option value="7d"${state.range === '7d' ? ' selected' : ''}>${L('7 дней', 'Last 7 days')}</option>
                        <option value="30d"${state.range === '30d' ? ' selected' : ''}>${L('30 дней', 'Last 30 days')}</option>
                        <option value="90d"${state.range === '90d' ? ' selected' : ''}>${L('90 дней', 'Last 90 days')}</option>
                        <option value="all"${state.range === 'all' ? ' selected' : ''}>${L('Всё время', 'All time')}</option>
                        <option value="custom"${state.range === 'custom' ? ' selected' : ''}>${L('Свой период', 'Custom')}</option>
                    </select>
                </div>
                <div class="builder-control filter-field analytics-custom-date" data-visible="${state.range === 'custom' ? '1' : '0'}">
                    <label class="highlight-label" for="analytics-from">${L('С', 'From')}</label>
                    <input id="analytics-from" type="date" class="search-input" value="${escapeAttr(state.from)}"${state.range === 'custom' ? '' : ' style="display:none"'}>
                </div>
                <div class="builder-control filter-field analytics-custom-date" data-visible="${state.range === 'custom' ? '1' : '0'}">
                    <label class="highlight-label" for="analytics-to">${L('По', 'To')}</label>
                    <input id="analytics-to" type="date" class="search-input" value="${escapeAttr(state.to)}"${state.range === 'custom' ? '' : ' style="display:none"'}>
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="analytics-os">${L('ОС', 'OS')}</label>
                    <select id="analytics-os" class="search-input builder-select">
                        <option value="">${L('Все ОС', 'All OS')}</option>
                        ${osOptions.map(o => `<option value="${escapeAttr(o)}"${o === state.os ? ' selected' : ''}>${escapeHtml(o)}</option>`).join('')}
                    </select>
                </div>
                <div class="builder-control filter-field">
                    <label class="highlight-label" for="analytics-version">${L('Версия', 'Version')}</label>
                    <select id="analytics-version" class="search-input builder-select">
                        <option value="">${L('Все версии', 'All versions')}</option>
                        ${versionOptions.map(v => `<option value="${escapeAttr(v)}"${v === state.version ? ' selected' : ''}>${escapeHtml(v)}</option>`).join('')}
                    </select>
                </div>
                <div class="analytics-filter-meta">
                    ${dataRange.min || dataRange.max ? `<span>${L('Данные:', 'Data:')} ${escapeHtml(dataRange.min || '—')} — ${escapeHtml(dataRange.max || '—')}</span>` : ''}
                    ${state.loading ? `<span class="analytics-loading">${L('Загрузка…', 'Loading…')}</span>` : ''}
                </div>
            </div>

            <div class="analytics-grid">
                <section class="card analytics-card analytics-span-6">
                    <div class="card-header">${L('Распределение ОС', 'OS Distribution')}</div>
                    <div class="analytics-card-body">
                        ${renderShareBars(osData, {
                            empty: L('Для этого проекта пока нет данных по ОС.', 'No OS telemetry recorded for this project yet.'),
                            subtitle: L('Доля уникальных пользователей', 'Share of unique users')
                        })}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-6">
                    <div class="card-header">${L('Среды выполнения и браузеры', 'Runtime & Browsers')}</div>
                    <div class="analytics-card-body">
                        ${renderShareBars(browserData, {
                            empty: L('Нет данных по браузерам и средам выполнения.', 'No browser or runtime telemetry recorded yet.'),
                            subtitle: L('Доля уникальных пользователей', 'Share of unique users'),
                            labelFor: labelBrowser
                        })}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-12">
                    <div class="card-header">${L('География', 'Regional Distribution')}</div>
                    <div class="analytics-map-body">
                        ${WorldMap(regionData)}
                    </div>
                    <p class="analytics-note">${L('На основе явных гео-данных или доверенных заголовков прокси (IP-хеши не угадываются).', 'Based on explicit geo context or trusted edge headers (never guessed from IP hashes).')}</p>
                </section>

                <section class="card analytics-card analytics-span-12">
                    <div class="card-header">
                        <span>${L('Стабильность и релизы', 'Version Health & Releases')}</span>
                        <span class="analytics-card-meta">${releases.length} ${L('версий', 'versions')}</span>
                    </div>
                    <div class="analytics-table-wrap">
                        ${renderReleaseTable(releases)}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-12">
                    <div class="card-header">
                        <span>${L('Доля событий телеметрии', 'Telemetry Events Share')}</span>
                        ${totalEvents > 0 ? `<span class="analytics-card-meta">${events.length} ${L('типов событий', 'event types')}</span>` : ''}
                    </div>
                    <div class="analytics-card-body">
                        ${renderEventShareCards(events, totalEvents)}
                    </div>
                </section>
            </div>
        </div>
    `;

    bindFilters(container);
    bindSorting(container);
}

function bindFilters(container) {
    const rangeSelect = container.querySelector('#analytics-range');
    if (rangeSelect) {
        rangeSelect.addEventListener('change', () => {
            state.range = rangeSelect.value;
            if (state.range === 'custom') {
                const fallback = rangeDates('30d');
                if (!state.from) state.from = fallback.from;
                if (!state.to) state.to = fallback.to;
            } else {
                const r = rangeDates(state.range);
                state.from = r.from;
                state.to = r.to;
            }
            rerender(container);
        });
    }
    const fromInput = container.querySelector('#analytics-from');
    const toInput = container.querySelector('#analytics-to');
    if (fromInput) {
        fromInput.addEventListener('change', () => {
            state.range = 'custom';
            state.from = fromInput.value;
            rerender(container);
        });
    }
    if (toInput) {
        toInput.addEventListener('change', () => {
            state.range = 'custom';
            state.to = toInput.value;
            rerender(container);
        });
    }
    const osSelect = container.querySelector('#analytics-os');
    if (osSelect) {
        osSelect.addEventListener('change', () => {
            state.os = osSelect.value;
            rerender(container);
        });
    }
    const versionSelect = container.querySelector('#analytics-version');
    if (versionSelect) {
        versionSelect.addEventListener('change', () => {
            state.version = versionSelect.value;
            rerender(container);
        });
    }
}

function rerender(container) {
    state.data = state.data || {};
    state.queryKey = '';
    state.lastFetchAt = 0;
    const project = store.projects.find(p => p.id === state.projectId);
    const projectName = project ? project.name : 'Project';
    const softwareVersion = (store.systemSettings && store.systemSettings._software_version) || 'CORE';
    renderView(container, projectName, softwareVersion, state.data);
    const queryKey = currentQueryKey();
    if (!state.loading) fetchStats(container, queryKey);
}

function bindSorting(container) {
    container.querySelectorAll('[data-analytics-sort]').forEach(btn => {
        btn.addEventListener('click', () => {
            const key = btn.getAttribute('data-analytics-sort');
            if (!key) return;
            if (state.sortKey === key) {
                state.sortDir = state.sortDir === 'asc' ? 'desc' : 'asc';
            } else {
                state.sortKey = key;
                state.sortDir = key === 'version' ? 'desc' : 'desc';
            }
            rerender(container);
        });
    });
}

function renderShareBars(data, options = {}) {
    const { empty, subtitle = '', labelFor = (x) => x } = options;
    if (!data || data.length === 0) {
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">${escapeHtml(empty || L('Пока нет данных.', 'No data yet.'))}</div></div>`;
    }
    const total = data.reduce((sum, item) => sum + item.count, 0) || 1;
    return `
        ${subtitle ? `<div class="analytics-share-subtitle">${escapeHtml(subtitle)}</div>` : ''}
        <div class="analytics-bars">
            ${data.map((item, idx) => {
                const pct = (item.count / total) * 100;
                const label = labelFor(item.name);
                const tooltip = isRu()
                    ? `${label}: ${item.count} польз. (${formatShare(item.count, total)})`
                    : `${label}: ${item.count} users (${formatShare(item.count, total)})`;
                return `
                    <div class="analytics-bar-row" title="${escapeAttr(tooltip)}">
                        <div class="analytics-bar-head">
                            <span class="analytics-bar-name">${escapeHtml(label)}</span>
                            <span class="analytics-bar-value">${escapeHtml(formatShare(item.count, total))}</span>
                        </div>
                        <div class="analytics-bar-track">
                            <div class="analytics-bar-fill analytics-bar-fill-${idx % 5}" style="width: ${Math.max(0, Math.min(100, pct)).toFixed(2)}%;"></div>
                        </div>
                    </div>
                `;
            }).join('')}
        </div>
    `;
}

function renderEventShareCards(events, total) {
    if (!events || events.length === 0 || total <= 0) {
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">${L('Для этого проекта пока нет пользовательских событий телеметрии.', 'No custom telemetry events recorded for this project yet.')}</div></div>`;
    }
    return `
        <div class="analytics-events-grid">
            ${events.map((event, idx) => {
                const share = formatShare(event.count, total);
                const pct = Math.max(0, Math.min(100, (event.count / total) * 100));
                return `
                    <div class="analytics-event-card" title="${escapeAttr(event.count)} ${L('событий', 'events')}">
                        <div class="analytics-event-top">
                            <span class="analytics-event-name">${escapeHtml(event.name)}</span>
                            <span class="analytics-event-pct">${escapeHtml(share)}</span>
                        </div>
                        <div class="analytics-event-track">
                            <div class="analytics-event-fill analytics-bar-fill-${idx % 5}" style="width: ${pct.toFixed(2)}%;"></div>
                        </div>
                        <div class="analytics-event-meta">${event.count.toLocaleString()} ${L('событий', 'events')}</div>
                    </div>
                `;
            }).join('')}
        </div>
    `;
}

function parseVersion(value) {
    return String(value || '').split(/[.\-+]/).map(part => {
        const n = parseInt(part, 10);
        return Number.isFinite(n) ? n : part;
    });
}

function sortedReleases(releases) {
    const dir = state.sortDir === 'asc' ? 1 : -1;
    const val = (r) => {
        switch (state.sortKey) {
            case 'version': return parseVersion(r.version);
            case 'stability': return r.stability === null || r.stability === undefined ? -1 : Number(r.stability);
            case 'adoption': return Number(r.adoption) || 0;
            case 'status': return r.stability === null || r.stability === undefined ? -1 : Number(r.stability);
            case 'sessions': return Number(r.total_sessions) || 0;
            case 'users':
            default: return Number(r.unique_users) || 0;
        }
    };
    return [...releases].sort((a, b) => {
        const va = val(a);
        const vb = val(b);
        if (Array.isArray(va) && Array.isArray(vb)) {
            const len = Math.max(va.length, vb.length);
            for (let i = 0; i < len; i++) {
                const x = va[i] ?? 0;
                const y = vb[i] ?? 0;
                if (x < y) return -1 * dir;
                if (x > y) return 1 * dir;
            }
            return 0;
        }
        if (va < vb) return -1 * dir;
        if (va > vb) return 1 * dir;
        return 0;
    });
}

function sortHeader(label, key) {
    const active = state.sortKey === key;
    const arrow = active ? (state.sortDir === 'asc' ? '▲' : '▼') : '⇅';
    return `<button type="button" class="analytics-sort-btn${active ? ' is-active' : ''}" data-analytics-sort="${escapeAttr(key)}" title="${L('Сортировать', 'Sort')}">${escapeHtml(label)} <span class="analytics-sort-arrow">${arrow}</span></button>`;
}

function renderReleaseTable(releases) {
    const serverTarget = store.systemSettings && store.systemSettings.stability_target;
    const stabilityTarget = parseFloat(serverTarget) || parseFloat(localStorage.getItem('fortenlog_stability_target')) || 98.0;

    if (releases.length === 0) {
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">${L('Не найдено телеметрии релизов. Убедитесь, что SDK передаёт информацию о версии.', 'No release telemetry found. Ensure your SDK sends release information.')}</div></div>`;
    }

    const totalUsers = releases.reduce((sum, r) => sum + (Number(r.unique_users) || 0), 0);
    const totalSessions = releases.reduce((sum, r) => sum + (Number(r.total_sessions) || 0), 0) || 1;
    const sorted = sortedReleases(releases);

    return `
        <table class="issue-table compact-table analytics-release-table">
            <thead>
                <tr>
                    <th>${sortHeader(L('Версия', 'Version'), 'version')}</th>
                    <th>${sortHeader(L('Пользователи', 'Users'), 'users')}</th>
                    <th>${sortHeader(L('Стабильность', 'Stability'), 'stability')}</th>
                    <th>${sortHeader(L('Принятие', 'Adoption'), 'adoption')}</th>
                    <th>${sortHeader(L('Сессии', 'Sessions'), 'sessions')}</th>
                    <th>${sortHeader(L('Статус', 'Status'), 'status')}</th>
                </tr>
            </thead>
            <tbody>
                ${sorted.map(r => {
                    const hasStability = r.stability !== null && r.stability !== undefined && Number.isFinite(Number(r.stability));
                    const stability = hasStability ? Number(r.stability) : null;
                    const adoptionRaw = Number.isFinite(Number(r.adoption)) ? Number(r.adoption) : 0;
                    const adoption = Math.max(0, Math.min(100, adoptionRaw));
                    const isHealthy = stability === null ? null : stability >= stabilityTarget;
                    const statusClass = isHealthy === null ? 'is-unknown' : (isHealthy ? 'is-healthy' : 'is-critical');
                    const statusLabel = isHealthy === null
                        ? L('НЕТ ДАННЫХ', 'NO DATA')
                        : (isHealthy ? L('НОРМА', 'HEALTHY') : L('КРИТИЧНО', 'CRITICAL'));
                    const sessions = Number(r.total_sessions) || 0;
                    const users = Number(r.unique_users) || 0;
                    return `
                        <tr>
                            <td class="analytics-release-version"><code title="${escapeAttr(r.version)}">${escapeHtml(r.version)}</code></td>
                            <td class="analytics-release-users">${users.toLocaleString()}</td>
                            <td class="analytics-release-stability ${statusClass}">${stability === null ? '—' : `${stability.toFixed(2)}%`}</td>
                            <td>
                                <div class="analytics-adoption">
                                    <div class="analytics-adoption-track">
                                        <div class="analytics-adoption-fill" style="width: ${adoption.toFixed(1)}%;"></div>
                                    </div>
                                    <span class="analytics-adoption-value">${adoption.toFixed(1)}%</span>
                                </div>
                            </td>
                            <td class="analytics-release-sessions">${sessions.toLocaleString()}</td>
                            <td>
                                <span class="tag-badge analytics-health-badge ${statusClass}">${statusLabel}</span>
                            </td>
                        </tr>
                    `;
                }).join('')}
            </tbody>
        </table>
    `;
}
