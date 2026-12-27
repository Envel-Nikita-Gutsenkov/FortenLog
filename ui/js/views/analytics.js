import { store } from '../store.js';
import { WorldMap } from '../components.js';
import { escapeHtml, escapeAttr } from '../utils.js';

export function renderAnalytics(container) {
    const projectId = store.currentProjectId;
    if (!projectId || projectId === 'all' || projectId === 'none') {
        renderProjectGate(container);
        return;
    }

    const stats = store.stats || {};
    const project = store.projects.find(p => p.id === projectId);
    const projectName = project ? project.name : 'Project';
    const softwareVersion = (store.systemSettings && store.systemSettings._software_version) || 'CORE';

    const osData = normalizeDistribution(stats.os_distribution);
    const browserData = normalizeDistribution(stats.browser_distribution);
    const regionData = normalizeDistribution(stats.region_distribution);
    const events = normalizeDistribution(stats.custom_events);
    const releases = Array.isArray(stats.releases) ? stats.releases : [];
    const totalEvents = events.reduce((sum, item) => sum + item.count, 0);

    container.innerHTML = `
        <div class="analytics-view">
            <div class="analytics-head">
                <div>
                    <h1 class="analytics-title">Analytics &amp; Insights</h1>
                    <p class="analytics-subtitle">
                        Telemetry for <b>${escapeHtml(projectName)}</b>
                    </p>
                </div>
                <div class="analytics-head-badges">
                    <span class="tag-badge analytics-badge-live">● TELEMETRY ACTIVE</span>
                    <span class="tag-badge analytics-badge-version">v${escapeHtml(softwareVersion)}</span>
                </div>
            </div>

            <div class="analytics-grid">
                <section class="card analytics-card analytics-span-6">
                    <div class="card-header">OS Distribution</div>
                    <div class="analytics-card-body">
                        ${renderShareBars(osData, {
                            empty: 'No OS telemetry recorded for this project yet.',
                            subtitle: 'Share of unique users'
                        })}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-6">
                    <div class="card-header">Runtime &amp; Browsers</div>
                    <div class="analytics-card-body">
                        ${renderShareBars(browserData, {
                            empty: 'No browser or runtime telemetry recorded yet.',
                            subtitle: 'Share of unique users',
                            labelFor: labelBrowser
                        })}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-8">
                    <div class="card-header">Regional Distribution</div>
                    <div class="analytics-map-body">
                        ${WorldMap(regionData)}
                    </div>
                    <p class="analytics-note">Based on explicit geo context or trusted edge headers (never guessed from IP hashes).</p>
                </section>

                <section class="card analytics-card analytics-span-4">
                    <div class="card-header">Version Health &amp; Releases</div>
                    <div class="analytics-table-wrap">
                        ${renderReleaseTable(releases)}
                    </div>
                </section>

                <section class="card analytics-card analytics-span-12">
                    <div class="card-header">
                        <span>Telemetry Events Share</span>
                        ${totalEvents > 0 ? `<span class="analytics-card-meta">${events.length} event types</span>` : ''}
                    </div>
                    <div class="analytics-card-body">
                        ${renderEventShareCards(events, totalEvents)}
                    </div>
                </section>
            </div>
        </div>
    `;
}

function renderProjectGate(container) {
    const projects = Array.isArray(store.projects) ? store.projects : [];
    container.innerHTML = `
        <div class="analytics-view">
            <div class="analytics-head">
                <div>
                    <h1 class="analytics-title">Analytics &amp; Insights</h1>
                    <p class="analytics-subtitle">Analytics are available per project. Pick a project to inspect its telemetry.</p>
                </div>
            </div>
            <div class="analytics-gate">
                ${projects.length === 0 ? `
                    <div class="analytics-empty-state">
                        <div class="analytics-empty-title">No projects available</div>
                        <div class="analytics-empty-text">Create a project first to start collecting telemetry.</div>
                    </div>
                ` : `
                    <div class="analytics-gate-hint">Select a project:</div>
                    <div class="analytics-project-grid">
                        ${projects.map(p => `
                            <button type="button" class="analytics-project-card" data-project-id="${escapeAttr(p.id)}">
                                <span class="analytics-project-name">${escapeHtml(p.name || p.id)}</span>
                                <span class="analytics-project-open">Open analytics →</span>
                            </button>
                        `).join('')}
                    </div>
                `}
            </div>
        </div>
    `;

    container.querySelectorAll('.analytics-project-card').forEach(btn => {
        btn.onclick = () => {
            if (typeof window.switchProject === 'function') {
                window.switchProject(btn.dataset.projectId);
            }
        };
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
    return String(name || '').toLowerCase() === 'electron' ? 'Electron (desktop app)' : name;
}

function renderShareBars(data, options = {}) {
    const { empty, subtitle = '', labelFor = (x) => x } = options;
    if (!data || data.length === 0) {
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">${escapeHtml(empty || 'No data yet.')}</div></div>`;
    }
    const total = data.reduce((sum, item) => sum + item.count, 0) || 1;
    return `
        ${subtitle ? `<div class="analytics-share-subtitle">${escapeHtml(subtitle)}</div>` : ''}
        <div class="analytics-bars">
            ${data.map((item, idx) => {
                const pct = (item.count / total) * 100;
                const label = labelFor(item.name);
                return `
                    <div class="analytics-bar-row" title="${escapeAttr(label)}: ${escapeAttr(item.count)} users (${escapeAttr(formatShare(item.count, total))})">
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
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">No custom telemetry events recorded for this project yet.</div></div>`;
    }
    return `
        <div class="analytics-events-grid">
            ${events.map((event, idx) => {
                const share = formatShare(event.count, total);
                const pct = Math.max(0, Math.min(100, (event.count / total) * 100));
                return `
                    <div class="analytics-event-card" title="${escapeAttr(event.count)} events">
                        <div class="analytics-event-top">
                            <span class="analytics-event-name">${escapeHtml(event.name)}</span>
                            <span class="analytics-event-pct">${escapeHtml(share)}</span>
                        </div>
                        <div class="analytics-event-track">
                            <div class="analytics-event-fill analytics-bar-fill-${idx % 5}" style="width: ${pct.toFixed(2)}%;"></div>
                        </div>
                        <div class="analytics-event-meta">${event.count.toLocaleString()} events</div>
                    </div>
                `;
            }).join('')}
        </div>
    `;
}

function renderReleaseTable(releases) {
    const totalSessions = releases.reduce((sum, r) => sum + (Number(r.total_sessions) || 0), 0) || 1;
    const serverTarget = store.systemSettings && store.systemSettings.stability_target;
    const stabilityTarget = parseFloat(serverTarget) || parseFloat(localStorage.getItem('fortenlog_stability_target')) || 98.0;

    if (releases.length === 0) {
        return `<div class="analytics-empty-state"><div class="analytics-empty-text">No release telemetry found. Ensure your SDK sends release information.</div></div>`;
    }

    return `
        <table class="issue-table compact-table analytics-release-table">
            <thead>
                <tr>
                    <th>Version</th>
                    <th>Users</th>
                    <th>Stability</th>
                    <th>Adoption</th>
                    <th>Status</th>
                </tr>
            </thead>
            <tbody>
                ${releases.map(r => {
                    const stability = Number.isFinite(Number(r.stability)) ? Number(r.stability) : 100;
                    const adoption = Math.round(((Number(r.total_sessions) || 0) / totalSessions) * 100);
                    const isHealthy = stability >= stabilityTarget;
                    return `
                        <tr>
                            <td class="analytics-release-version"><code title="${escapeAttr(r.version)}">${escapeHtml(r.version)}</code></td>
                            <td class="analytics-release-users">${Number(r.unique_users) || 0}</td>
                            <td class="analytics-release-stability ${isHealthy ? 'is-healthy' : 'is-critical'}">${stability.toFixed(2)}%</td>
                            <td>
                                <div class="analytics-adoption">
                                    <div class="analytics-adoption-track">
                                        <div class="analytics-adoption-fill" style="width: ${Math.max(0, Math.min(100, adoption))}%;"></div>
                                    </div>
                                    <span class="analytics-adoption-value">${adoption}%</span>
                                </div>
                            </td>
                            <td>
                                <span class="tag-badge analytics-health-badge ${isHealthy ? 'is-healthy' : 'is-critical'}">${isHealthy ? 'HEALTHY' : 'CRITICAL'}</span>
                            </td>
                        </tr>
                    `;
                }).join('')}
            </tbody>
        </table>
    `;
}
