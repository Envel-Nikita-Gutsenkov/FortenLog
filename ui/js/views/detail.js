import { api, refreshData } from '../api.js';
import { store } from '../store.js';
import { maskSensitive, escapeHtml, escapeAttr, safeUrl, formatRelativeTime } from '../utils.js';

// ---------------------------------------------------------------------------
// Detail view state (reset on every renderIssueDetail call)
// ---------------------------------------------------------------------------

let state = null;
let searchTimer = null;

const TABS = ['highlights', 'stacktrace', 'breadcrumbs', 'tags', 'context', 'events', 'users', 'json'];

function createInitialState(issue, issueId) {
    return {
        issue,
        issueId,
        projectId: issue.project_id,
        activeTab: 'highlights',
        filters: { search: '', environment: '', release: '', os: '', browser: '', region: '', event_type: '', ip: '' },
        facets: { environment: [], release: [], os: [], browser: [], region: [], event_type: [] },
        events: [],
        total: 0,
        allTotal: 0,
        hasMore: false,
        eventsLoading: false,
        eventsLoadingMore: false,
        eventsError: null,
        selectedEventId: null,
        eventData: null,
        eventLoading: false,
        eventError: null,
        requestSeq: 0,
        eventSeq: 0,
        stack: { order: 'newest', inAppOnly: false, showContext: true, exceptionIndex: 0, threadIndex: 0, frameQuery: '' },
        breadcrumbs: { level: 'all', category: '', search: '', order: 'oldest', showData: true },
        tags: { search: '' },
        context: { search: '', raw: false },
        jsonCompact: false,
        users: { list: [], loaded: false, loading: false, error: null, search: '', sort: 'events' },
    };
}

// ---------------------------------------------------------------------------
// Small formatting helpers
// ---------------------------------------------------------------------------

function esc(value) {
    return escapeHtml(value === null || value === undefined ? '' : String(value));
}

function parseDate(value) {
    if (value === null || value === undefined || value === '') return null;
    if (typeof value === 'number') {
        // Heuristic: Sentry timestamps are seconds, while JS uses milliseconds.
        const ms = value < 1e11 ? value * 1000 : value;
        const d = new Date(ms);
        return isNaN(d.getTime()) ? null : d;
    }
    const str = String(value);
    let d = new Date(str);
    if (isNaN(d.getTime())) {
        // SQLite "YYYY-MM-DD HH:MM:SS" (no timezone) parses in some browsers as local; try UTC.
        d = new Date(str.replace(' ', 'T') + 'Z');
    }
    return isNaN(d.getTime()) ? null : d;
}

function fmtDateTime(value) {
    const d = parseDate(value);
    if (!d) return String(value || '—');
    return d.toLocaleString([], { year: 'numeric', month: 'short', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

function fmtTime(value) {
    const d = parseDate(value);
    if (!d) return '';
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

function fmtRelative(value) {
    const d = parseDate(value);
    if (!d) return '';
    return formatRelativeTime(d);
}

function truncate(str, max = 120) {
    const s = String(str === null || str === undefined ? '' : str);
    return s.length > max ? s.slice(0, max - 1) + '…' : s;
}

function safeMaskedValue(key, val) {
    if (val === null || val === undefined) return '';
    if (typeof val === 'string' || typeof val === 'number') {
        const masked = maskSensitive(String(key), String(val));
        return masked === '' && String(val) !== '' ? String(val) : String(masked);
    }
    try {
        const maskedKeys = ['api_key', 'token', 'password', 'secret', 'auth', 'email'];
        if (maskedKeys.some(s => String(key).toLowerCase().includes(s))) return '********';
        return JSON.stringify(val);
    } catch (_) {
        return String(val);
    }
}

// Recursively mask sensitive values while preserving object structure for JSON views.
function maskStructuredValue(key, val, depth = 0) {
    if (val === null || val === undefined) return val;
    if (typeof val === 'string' || typeof val === 'number') {
        const str = String(val);
        const masked = maskSensitive(String(key), str);
        return masked === '' && str !== '' ? str : masked;
    }
    if (typeof val !== 'object') return val;
    if (depth >= 6) return '********';
    if (Array.isArray(val)) {
        return val.map(item => maskStructuredValue(key, item, depth + 1));
    }
    const out = {};
    for (const [k, v] of Object.entries(val)) {
        out[k] = maskStructuredValue(k, v, depth + 1);
    }
    return out;
}

// ---------------------------------------------------------------------------
// Main entry point
// ---------------------------------------------------------------------------

export async function renderIssueDetail(container) {
    const issueId = store.currentIssueId;
    if (!issueId) {
        window.navigate('issues');
        return;
    }

    container.innerHTML = `
        <div style="padding: 100px; text-align: center; color: var(--text-secondary); display: flex; flex-direction: column; justify-content: center; align-items: center; gap: 20px;">
            <div style="width: 40px; height: 40px; border: 3px solid rgba(255,255,255,0.05); border-left-color: var(--accent); border-radius: 50%; animation: spin 1s linear infinite;"></div>
            <p style="font-weight: 800; font-family: 'Roboto Mono', monospace; font-size: 11px; letter-spacing: 2.5px;">FETCHING_ISSUE_METADATA...</p>
        </div>
    `;

    let issue = null;
    const requestedProject = store.currentIssueProjectId || store.currentProjectId || 'all';
    const projects = Array.isArray(store.projects) ? store.projects : [];
    const initialProjectId = requestedProject !== 'all' ? requestedProject : (projects[0]?.id || 'all');
    const candidateIds = [];
    if (initialProjectId && initialProjectId !== 'all') candidateIds.push(initialProjectId);
    for (const p of projects) {
        if (p && p.id && !candidateIds.includes(p.id)) candidateIds.push(p.id);
    }

    try {
        for (const pid of candidateIds) {
            const res = await api(`/api/projects/${encodeURIComponent(pid)}/issues/${encodeURIComponent(issueId)}`);
            if (res.status === 200 && res.data && !res.data.error) {
                issue = res.data;
                break;
            }
            if (res.status !== 404 && res.status !== 403) break;
        }
    } catch (err) {
        console.error('Failed to fetch issue metadata:', err);
    }

    if (!issue) {
        console.warn('Issue metadata not found. Generating fallback issue view so it can be managed.');
        issue = {
            id: issueId,
            project_id: initialProjectId === 'all' ? (store.projects[0]?.id || 'default') : initialProjectId,
            title: 'Unknown Issue (Metadata Missing)',
            status: 'unhandled',
            count: 0,
            users_affected: 0,
            is_suppressed: false,
            culprit: 'Unknown/Test Event'
        };
    }

    state = createInitialState(issue, issueId);
    if (searchTimer) { clearTimeout(searchTimer); searchTimer = null; }
    window.activeIssueProjectId = issue.project_id;
    window.stackTraceOrder = state.stack.order;

    container.innerHTML = buildShellHtml(issue);
    bindDetailEvents(container);

    await loadEvents(container);
}

function buildShellHtml(issue) {
    const titleText = String(issue.title || 'Unknown Issue');
    const titleParts = titleText.split(':');
    const titleType = titleParts[0] || 'Error';
    const titleMessage = titleParts.slice(1).join(':') || titleText;
    const statusText = String(issue.status || 'unhandled');
    const statusClass = issue.status === 'resolved' ? 'resolved' : 'unhandled';

    return `
        <div class="detail-container issue-detail">
            <header class="detail-header-sentry issue-detail-header">
                <div class="issue-hero">
                    <div class="issue-hero-main">
                        <div class="issue-type-row">
                            <span class="issue-kind">${esc(titleType)}</span>
                            <span class="issue-status-badge ${statusClass}">${esc(statusText.toUpperCase())}</span>
                            ${issue.is_suppressed ? '<span class="issue-status-badge issue-suppressed-badge">SUPPRESSED</span>' : ''}
                            ${issue.resolved_in_version ? `<span class="issue-status-badge issue-fix-badge">Fixed in ${esc(issue.resolved_in_version)}</span>` : ''}
                        </div>
                        <h1 class="detail-msg issue-hero-title">${esc(titleMessage)}</h1>
                        <div class="issue-culprit-row">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>
                            <span class="issue-culprit">${esc(issue.culprit)}</span>
                        </div>
                    </div>
                    <div class="issue-header-stats">
                        <div class="issue-stat">
                            <div class="issue-stat-label">Events</div>
                            <div class="issue-stat-value">${esc(issue.count)}</div>
                        </div>
                        <div class="issue-stat">
                            <div class="issue-stat-label">Users</div>
                            <div class="issue-stat-value issue-stat-link" data-action="tab" data-tab="users" title="View affected users">${esc(issue.users_affected)}</div>
                        </div>
                        <div class="issue-stat issue-stat-wide">
                            <div class="issue-stat-label">First seen</div>
                            <div class="issue-stat-date" title="${escapeAttr(issue.first_seen || '')}">${esc(fmtDateTime(issue.first_seen))}</div>
                        </div>
                        <div class="issue-stat issue-stat-wide">
                            <div class="issue-stat-label">Last seen</div>
                            <div class="issue-stat-date" title="${escapeAttr(issue.last_seen || '')}">${esc(fmtDateTime(issue.last_seen))}</div>
                        </div>
                    </div>
                </div>

                <div class="issue-action-bar">
                    <div class="issue-action-group">
                        <input type="text" id="fix-version" class="issue-input issue-fix-input" placeholder="Fixed in version…" value="${escapeAttr(issue.resolved_in_version || '')}">
                        <button class="btn btn-primary issue-action-btn" data-action="resolve-with-version">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M20 6L9 17l-5-5"/></svg>
                            Resolve
                        </button>
                    </div>
                    <div class="issue-action-group issue-utility-group">
                        <button class="btn issue-action-btn ${issue.is_suppressed ? '' : 'issue-btn-warning'}" data-action="suppress-issue" data-state="${!issue.is_suppressed}">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><path d="M4.93 4.93l14.14 14.14"/></svg>
                            ${issue.is_suppressed ? 'Unsuppress' : 'Suppress'}
                        </button>
                        <button class="btn issue-action-btn" data-action="copy-issue">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="9" y="9" width="13" height="13" rx="2" ry="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
                            Copy
                        </button>
                        <div class="issue-export-control">
                            <select id="export-format" class="issue-export-select" aria-label="Export format">
                                <option value="json">JSON</option>
                                <option value="csv">CSV</option>
                            </select>
                            <button class="btn issue-export-btn" data-action="export-issue">
                                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3"/></svg>
                                Export
                            </button>
                        </div>
                        <span class="issue-action-divider" aria-hidden="true"></span>
                        <button class="btn issue-action-btn issue-btn-danger" data-action="delete-issue">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6"/></svg>
                            Delete
                        </button>
                        <button class="btn issue-action-btn" data-action="navigate-issues">
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M19 12H5M12 19l-7-7 7-7"/></svg>
                            Back
                        </button>
                    </div>
                </div>
            </header>

            <div class="issue-filter-shell">
                <div class="issue-filter-row">
                    <div class="issue-event-nav">
                        <button class="btn issue-nav-btn" data-action="event-prev" title="Newer event" disabled>← Newer</button>
                        <div class="issue-event-meta">
                            <div id="issue-event-position" class="issue-event-position">Loading events…</div>
                            <button id="issue-event-id" class="issue-event-id-btn" data-action="copy-event-id" title="Copy event ID" hidden></button>
                        </div>
                        <button class="btn issue-nav-btn" data-action="event-next" title="Older event" disabled>Older →</button>
                        <span id="issue-event-count" class="issue-event-count"></span>
                    </div>
                    <div class="issue-filter-controls">
                        <div class="issue-filter-field issue-filter-field-search">
                            <span class="issue-filter-label">Search events</span>
                            <div class="issue-search-wrap">
                                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
                                <input id="issue-search" class="issue-input issue-search-input" type="search" placeholder="Event id, title, release, IP…" data-filter="search" autocomplete="off">
                            </div>
                        </div>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">Environment</span>
                            <select class="issue-select" data-filter="environment"></select>
                        </label>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">Release</span>
                            <select class="issue-select" data-filter="release"></select>
                        </label>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">OS</span>
                            <select class="issue-select" data-filter="os"></select>
                        </label>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">Browser</span>
                            <select class="issue-select" data-filter="browser"></select>
                        </label>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">Region</span>
                            <select class="issue-select" data-filter="region"></select>
                        </label>
                        <label class="issue-filter-field">
                            <span class="issue-filter-label">Event type</span>
                            <select class="issue-select" data-filter="event_type"></select>
                        </label>
                        <button class="btn issue-reset-btn" data-action="reset-filters" disabled>Reset</button>
                    </div>
                </div>
                <div id="issue-active-filters" class="issue-active-filters"></div>
            </div>

            <div class="detail-nav issue-tabs">
                <button class="nav-link active" data-action="tab" data-tab="highlights">Highlights</button>
                <button class="nav-link" data-action="tab" data-tab="stacktrace">Stack Trace <span class="issue-tab-count" data-tab-count="stacktrace"></span></button>
                <button class="nav-link" data-action="tab" data-tab="breadcrumbs">Breadcrumbs <span class="issue-tab-count" data-tab-count="breadcrumbs"></span></button>
                <button class="nav-link" data-action="tab" data-tab="tags">Tags <span class="issue-tab-count" data-tab-count="tags"></span></button>
                <button class="nav-link" data-action="tab" data-tab="context">Context <span class="issue-tab-count" data-tab-count="context"></span></button>
                <button class="nav-link" data-action="tab" data-tab="events">Events <span class="issue-tab-count" data-tab-count="events"></span></button>
                <button class="nav-link" data-action="tab" data-tab="users">Users <span class="issue-tab-count" data-tab-count="users"></span></button>
                <button class="nav-link" data-action="tab" data-tab="json">JSON</button>
            </div>

            <div id="event-detail-content" class="issue-detail-content">
                ${loadingHtml('FETCHING_EVENT_PAYLOAD...')}
            </div>
        </div>
    `;
}

function loadingHtml(label = 'LOADING...') {
    return `
        <div class="issue-loading">
            <div class="spinner"></div>
            <p style="margin-top: 16px; font-weight: 800; letter-spacing: 1px; font-size: 11px;">${esc(label)}</p>
        </div>
    `;
}

function emptyHtml(text) {
    return `<div class="no-data issue-empty">${esc(text)}</div>`;
}

// ---------------------------------------------------------------------------
// Event delegation
// ---------------------------------------------------------------------------

function bindDetailEvents(container) {
    const detailRoot = container.querySelector('.detail-container');
    if (!detailRoot) return;

    detailRoot.addEventListener('click', (e) => {
        const actionEl = e.target.closest('[data-action]');
        if (!actionEl) return;
        const action = actionEl.getAttribute('data-action');

        switch (action) {
            case 'resolve-with-version': e.preventDefault(); window.resolveIssueWithVersion(); break;
            case 'suppress-issue': e.preventDefault(); window.suppressIssue(actionEl.getAttribute('data-state') === 'true'); break;
            case 'delete-issue': e.preventDefault(); window.deleteIssuePermanently(); break;
            case 'copy-issue': e.preventDefault(); window.copyIssueToClipboard(); break;
            case 'export-issue': e.preventDefault(); window.exportIssue(); break;
            case 'navigate-issues': e.preventDefault(); window.navigate('issues'); break;
            case 'tab':
                e.preventDefault();
                switchTab(container, actionEl.getAttribute('data-tab'));
                break;
            case 'event-prev':
                e.preventDefault();
                stepEvent(container, -1);
                break;
            case 'event-next':
                e.preventDefault();
                stepEvent(container, 1);
                break;
            case 'select-event':
                e.preventDefault();
                selectEvent(container, actionEl.getAttribute('data-event-id'), true);
                break;
            case 'reset-filters':
                e.preventDefault();
                resetFilters(container);
                break;
            case 'clear-filter': {
                e.preventDefault();
                const key = actionEl.getAttribute('data-filter');
                state.filters[key] = '';
                applyFilters(container);
                break;
            }
            case 'stack-order':
                e.preventDefault();
                setStackOrder(container, actionEl.getAttribute('data-order'));
                break;
            case 'stack-toggle': {
                e.preventDefault();
                const key = actionEl.getAttribute('data-key');
                if (key in state.stack) {
                    state.stack[key] = !state.stack[key];
                    renderCurrentTab(container);
                }
                break;
            }
            case 'copy-event-id':
                e.preventDefault();
                copyText(state.selectedEventId || '', actionEl, 'Copy event ID');
                break;
            case 'copy-json':
                e.preventDefault();
                copyText(JSON.stringify(state.eventData || {}, null, 2), actionEl, 'Copy JSON');
                break;
            case 'json-toggle':
                e.preventDefault();
                state.jsonCompact = !state.jsonCompact;
                renderCurrentTab(container);
                break;
            case 'bc-level': {
                e.preventDefault();
                state.breadcrumbs.level = actionEl.getAttribute('data-level') || 'all';
                renderCurrentTab(container);
                break;
            }
            case 'bc-order':
                e.preventDefault();
                state.breadcrumbs.order = state.breadcrumbs.order === 'newest' ? 'oldest' : 'newest';
                renderCurrentTab(container);
                break;
            case 'bc-data-toggle':
                e.preventDefault();
                state.breadcrumbs.showData = !state.breadcrumbs.showData;
                renderCurrentTab(container);
                break;
            case 'context-raw-toggle':
                e.preventDefault();
                state.context.raw = !state.context.raw;
                renderCurrentTab(container);
                break;
            case 'filter-ip': {
                e.preventDefault();
                const ip = actionEl.getAttribute('data-ip');
                if (!ip) break;
                state.filters.ip = ip;
                state.selectedEventId = null;
                state.eventData = null;
                state.activeTab = 'events';
                syncActiveTabNav(container);
                loadEvents(container);
                break;
            }
            case 'load-more-events':
                e.preventDefault();
                loadMoreEvents(container);
                break;
            default:
                break;
        }
    });

    detailRoot.addEventListener('change', (e) => {
        const target = e.target;
        if (target.matches('select[data-filter]')) {
            state.filters[target.getAttribute('data-filter')] = target.value;
            applyFilters(container);
            return;
        }
        if (target.matches('[data-stack-exception]')) {
            state.stack.exceptionIndex = Number(target.value) || 0;
            renderCurrentTab(container);
            return;
        }
        if (target.matches('[data-stack-thread]')) {
            state.stack.threadIndex = Number(target.value) || 0;
            renderCurrentTab(container);
            return;
        }
        if (target.matches('[data-bc-category]')) {
            state.breadcrumbs.category = target.value;
            refreshBreadcrumbList(container);
            return;
        }
        if (target.matches('[data-users-sort]')) {
            state.users.sort = target.value;
            refreshUsersTable(container);
            return;
        }
    });

    detailRoot.addEventListener('input', (e) => {
        const target = e.target;
        if (target.matches('[data-filter="search"]')) {
            if (searchTimer) clearTimeout(searchTimer);
            searchTimer = setTimeout(() => {
                searchTimer = null;
                applyFilters(container);
            }, 320);
            return;
        }
        if (target.matches('[data-stack-search]')) {
            state.stack.frameQuery = target.value;
            refreshStackFrames(container);
            return;
        }
        if (target.matches('[data-bc-search]')) {
            state.breadcrumbs.search = target.value;
            refreshBreadcrumbList(container);
            return;
        }
        if (target.matches('[data-tags-search]')) {
            state.tags.search = target.value;
            refreshTagsGrid(container);
            return;
        }
        if (target.matches('[data-context-search]')) {
            state.context.search = target.value;
            refreshContextBody(container);
            return;
        }
        if (target.matches('[data-users-search]')) {
            state.users.search = target.value;
            refreshUsersTable(container);
            return;
        }
    });

    // Fix-version input focus styling
    const fixVersionInput = detailRoot.querySelector('#fix-version');
    if (fixVersionInput) {
        fixVersionInput.addEventListener('focus', () => { fixVersionInput.style.borderColor = 'var(--accent)'; });
        fixVersionInput.addEventListener('blur', () => { fixVersionInput.style.borderColor = 'var(--border)'; });
    }
}

async function copyText(text, buttonEl, defaultTitle) {
    if (!text) return;
    try {
        await navigator.clipboard.writeText(text);
        if (buttonEl) {
            const oldTitle = buttonEl.getAttribute('title') || defaultTitle;
            buttonEl.setAttribute('title', 'Copied!');
            if (buttonEl.classList.contains('btn')) {
                const oldText = buttonEl.textContent;
                buttonEl.textContent = 'Copied!';
                setTimeout(() => { buttonEl.textContent = oldText; buttonEl.setAttribute('title', oldTitle); }, 1500);
            } else {
                setTimeout(() => { buttonEl.setAttribute('title', oldTitle); }, 1500);
            }
        }
    } catch (_) {
        window.alert('Failed to copy to clipboard.');
    }
}

// ---------------------------------------------------------------------------
// Filtering + event loading
// ---------------------------------------------------------------------------

function hasActiveFilters() {
    return Object.values(state.filters).some(v => String(v || '').trim() !== '');
}

function syncFiltersFromDom(container) {
    container.querySelectorAll('[data-filter="search"]').forEach(input => {
        state.filters.search = input.value;
    });
    container.querySelectorAll('select[data-filter]').forEach(select => {
        state.filters[select.getAttribute('data-filter')] = select.value;
    });
}

function eventsUrl(offset = 0) {
    const params = new URLSearchParams();
    Object.entries(state.filters).forEach(([key, value]) => {
        const v = String(value || '').trim();
        if (v) params.set(key, v);
    });
    params.set('limit', '200');
    if (offset > 0) params.set('offset', String(offset));
    return `/api/projects/${encodeURIComponent(state.projectId)}/issues/${encodeURIComponent(state.issueId)}/events?${params.toString()}`;
}

function normalizeEventsPayload(data) {
    if (Array.isArray(data)) {
        return { events: data, total: data.length, all_total: data.length, offset: 0, has_more: false, facets: {} };
    }
    if (data && Array.isArray(data.events)) {
        return {
            events: data.events,
            total: Number(data.total ?? data.events.length),
            all_total: Number(data.all_total ?? data.total ?? data.events.length),
            offset: Number(data.offset || 0),
            has_more: !!data.has_more,
            facets: data.facets && typeof data.facets === 'object' ? data.facets : {},
        };
    }
    return { events: [], total: 0, all_total: 0, offset: 0, has_more: false, facets: {} };
}

async function loadEvents(container) {
    const myState = state;
    if (!myState) return;
    const seq = ++myState.requestSeq;
    myState.eventsLoading = true;
    myState.eventsError = null;
    myState.events = [];
    myState.total = 0;
    myState.hasMore = false;
    myState.selectedEventId = null;
    myState.eventData = null;
    myState.eventError = null;
    myState.eventLoading = false;
    ++myState.eventSeq;

    renderCurrentTab(container);
    updateEventNav(container);

    let data = null;
    let error = null;
    try {
        const res = await api(eventsUrl(0));
        if (res.status === 200) {
            data = normalizeEventsPayload(res.data);
        } else {
            error = res.error || `Failed to load events (${res.status})`;
        }
    } catch (err) {
        error = 'Failed to load events';
        console.error('Failed to load issue events:', err);
    }

    if (state !== myState || seq !== myState.requestSeq) return;

    myState.eventsLoading = false;
    if (error) {
        myState.eventsError = error;
        renderEventFilterControls(container);
        updateEventNav(container);
        renderCurrentTab(container);
        return;
    }

    myState.events = data.events;
    myState.total = data.total;
    myState.allTotal = data.all_total;
    myState.hasMore = data.has_more;
    myState.facets = Object.assign({ environment: [], release: [], os: [], browser: [], region: [], event_type: [] }, data.facets || {});

    if (myState.events.length > 0) {
        myState.selectedEventId = myState.events[0].id;
    }

    renderEventFilterControls(container);
    renderCurrentTab(container);
    updateEventNav(container);
    updateTabCounts(container);

    if (myState.selectedEventId) {
        await loadEventDetail(container, myState.selectedEventId);
    }
}

async function loadMoreEvents(container) {
    const myState = state;
    if (!myState || myState.eventsLoadingMore || !myState.hasMore) return;
    myState.eventsLoadingMore = true;
    renderCurrentTab(container);
    let data = null;
    let error = null;
    try {
        const res = await api(eventsUrl(myState.events.length));
        if (res.status === 200) data = normalizeEventsPayload(res.data);
        else error = res.error || `Failed to load more events (${res.status})`;
    } catch (err) {
        error = 'Failed to load more events';
        console.error('Failed to load more events:', err);
    }
    if (state !== myState) return;
    myState.eventsLoadingMore = false;
    if (error) {
        myState.eventsError = error;
        renderCurrentTab(container);
        return;
    }
    const existing = new Set(myState.events.map(e => e.id));
    for (const ev of data.events) {
        if (!existing.has(ev.id)) {
            myState.events.push(ev);
            existing.add(ev.id);
        }
    }
    myState.total = data.total;
    myState.allTotal = data.all_total;
    myState.hasMore = data.has_more;
    renderEventFilterControls(container);
    renderCurrentTab(container);
    updateEventNav(container);
    updateTabCounts(container);
}

async function loadEventDetail(container, eventId) {
    const myState = state;
    if (!myState || !eventId) return;
    const seq = ++myState.eventSeq;
    myState.eventLoading = true;
    myState.eventError = null;
    if (myState.activeTab !== 'events' && myState.activeTab !== 'users') {
        renderCurrentTab(container);
    }
    let data = null;
    let error = null;
    try {
        const res = await api(`/api/projects/${encodeURIComponent(myState.projectId)}/issues/${encodeURIComponent(myState.issueId)}/events/${encodeURIComponent(eventId)}`);
        if (res.status === 200 && res.data && !res.data.error) {
            data = res.data;
        } else {
            error = res.error || res.data?.error || `Failed to load event (${res.status})`;
        }
    } catch (err) {
        error = 'Failed to load event';
        console.error('Failed to load event detail:', err);
    }
    if (state !== myState || seq !== myState.eventSeq) return;
    myState.eventLoading = false;
    if (error) {
        myState.eventData = null;
        myState.eventError = error;
    } else {
        myState.eventData = data;
    }
    updateEventNav(container);
    updateTabCounts(container);
    if (myState.activeTab !== 'events' && myState.activeTab !== 'users') {
        renderCurrentTab(container);
    }
}

function applyFilters(container) {
    if (!state) return;
    syncFiltersFromDom(container);
    if (searchTimer) { clearTimeout(searchTimer); searchTimer = null; }
    ++state.eventSeq;
    loadEvents(container);
}

function resetFilters(container) {
    if (!state) return;
    state.filters = { search: '', environment: '', release: '', os: '', browser: '', region: '', event_type: '', ip: '' };
    const searchInput = container.querySelector('[data-filter="search"]');
    if (searchInput) searchInput.value = '';
    container.querySelectorAll('select[data-filter]').forEach(sel => { sel.value = ''; });
    if (searchTimer) { clearTimeout(searchTimer); searchTimer = null; }
    ++state.eventSeq;
    loadEvents(container);
}

function stepEvent(container, delta) {
    if (!state || state.events.length === 0) return;
    let idx = state.events.findIndex(e => e.id === state.selectedEventId);
    if (idx < 0) idx = 0;
    const nextIdx = idx + delta;
    if (nextIdx < 0 || nextIdx >= state.events.length) return;
    selectEvent(container, state.events[nextIdx].id, false);
}

function selectEvent(container, eventId, switchToHighlights) {
    if (!state || !eventId) return;
    const exists = state.events.some(e => e.id === eventId);
    if (!exists) return;
    const changed = state.selectedEventId !== eventId;
    state.selectedEventId = eventId;
    if (changed) {
        state.eventData = null;
        state.eventError = null;
        state.eventLoading = true;
        state.stack.exceptionIndex = 0;
        state.stack.threadIndex = 0;
        state.stack.frameQuery = '';
        state.breadcrumbs.level = 'all';
        state.breadcrumbs.category = '';
        state.breadcrumbs.search = '';
        state.tags.search = '';
        state.context.search = '';
    }
    if (switchToHighlights && state.activeTab !== 'highlights') {
        state.activeTab = 'highlights';
        syncActiveTabNav(container);
    }
    updateEventNav(container);
    if (state.activeTab === 'events') {
        renderCurrentTab(container);
    }
    if (changed || !state.eventData) {
        loadEventDetail(container, eventId);
    }
}

// ---------------------------------------------------------------------------
// Header / filter bar updates
// ---------------------------------------------------------------------------

function updateEventNav(container) {
    if (!state) return;
    const posEl = container.querySelector('#issue-event-position');
    const idBtn = container.querySelector('#issue-event-id');
    const countEl = container.querySelector('#issue-event-count');
    const prevBtn = container.querySelector('[data-action="event-prev"]');
    const nextBtn = container.querySelector('[data-action="event-next"]');
    const idx = state.events.findIndex(e => e.id === state.selectedEventId);

    if (posEl) {
        if (state.eventsLoading) posEl.textContent = 'Loading events…';
        else if (state.events.length === 0) posEl.textContent = 'No matching events';
        else if (idx >= 0) {
            const more = state.total > state.events.length ? ` · ${state.events.length} loaded of ${state.total}` : '';
            posEl.textContent = `Event ${idx + 1} of ${state.events.length}${more}`;
        } else {
            posEl.textContent = `${state.events.length} event${state.events.length === 1 ? '' : 's'}`;
        }
    }
    if (idBtn) {
        if (state.selectedEventId) {
            idBtn.hidden = false;
            idBtn.textContent = state.selectedEventId;
            idBtn.setAttribute('title', 'Copy event ID: ' + state.selectedEventId);
        } else {
            idBtn.hidden = true;
            idBtn.textContent = '';
        }
    }
    if (countEl) {
        if (state.eventsLoading) countEl.textContent = '';
        else if (hasActiveFilters()) countEl.textContent = `${state.total} matching of ${state.allTotal} events`;
        else if (state.total > state.events.length) countEl.textContent = `${state.events.length} of ${state.total} events`;
        else countEl.textContent = `${state.total} event${state.total === 1 ? '' : 's'}`;
    }
    if (prevBtn) prevBtn.disabled = state.eventsLoading || idx <= 0;
    if (nextBtn) nextBtn.disabled = state.eventsLoading || idx < 0 || idx >= state.events.length - 1;
}

function buildSelectOptions(facetList, current, placeholder = 'All') {
    const items = Array.isArray(facetList) ? facetList : [];
    const opts = [`<option value="">${escapeHtml(placeholder)}</option>`];
    let found = !current;
    for (const item of items) {
        const value = String(item?.value ?? '');
        if (!value) continue;
        const count = Number(item?.count ?? 0);
        if (value === current) found = true;
        opts.push(`<option value="${escapeAttr(value)}"${value === current ? ' selected' : ''}>${escapeHtml(truncate(value, 48))}${count > 0 ? ` (${count})` : ''}</option>`);
    }
    if (!found && current) {
        opts.push(`<option value="${escapeAttr(current)}" selected>${escapeHtml(truncate(current, 48))}</option>`);
    }
    return opts.join('');
}

function renderEventFilterControls(container) {
    if (!state) return;
    const filters = state.filters;
    const facets = state.facets || {};
    const selectMap = {
        environment: [facets.environment, 'All'],
        release: [facets.release, 'All'],
        os: [facets.os, 'All'],
        browser: [facets.browser, 'All'],
        region: [facets.region, 'All'],
        event_type: [facets.event_type, 'All'],
    };
    Object.entries(selectMap).forEach(([key, [list, placeholder]]) => {
        const sel = container.querySelector(`select[data-filter="${key}"]`);
        if (!sel) return;
        sel.innerHTML = buildSelectOptions(list, filters[key], placeholder);
        sel.value = filters[key] || '';
    });
    const searchInput = container.querySelector('[data-filter="search"]');
    if (searchInput && document.activeElement !== searchInput) {
        searchInput.value = filters.search || '';
    }
    const resetBtn = container.querySelector('[data-action="reset-filters"]');
    if (resetBtn) resetBtn.disabled = !hasActiveFilters();

    const chipsEl = container.querySelector('#issue-active-filters');
    if (chipsEl) {
        const chips = [];
        if (filters.ip) {
            chips.push(`<span class="issue-chip">IP: ${esc(filters.ip)} <button class="issue-chip-remove" data-action="clear-filter" data-filter="ip" title="Remove IP filter">×</button></span>`);
        }
        if (filters.search && document.activeElement !== searchInput) {
            // Search text is visible in its input; no need to duplicate as a chip.
        }
        chipsEl.innerHTML = chips.join('');
    }
}

function renderFilterBar(container) {
    renderEventFilterControls(container);
    updateEventNav(container);
}

// ---------------------------------------------------------------------------
// Tabs
// ---------------------------------------------------------------------------

function syncActiveTabNav(container) {
    container.querySelectorAll('.issue-tabs .nav-link').forEach(link => {
        link.classList.toggle('active', link.getAttribute('data-tab') === state.activeTab);
    });
}

function switchTab(container, tab) {
    if (!state || !TABS.includes(tab)) return;
    state.activeTab = tab;
    syncActiveTabNav(container);
    if (tab === 'users' && !state.users.loaded && !state.users.loading) {
        loadUsers(container);
    }
    renderCurrentTab(container);
}

function getTopLevelCounts(data) {
    const result = { breadcrumbs: 0, tags: 0, context: 0, stacktrace: 0 };
    if (!data) return result;
    result.breadcrumbs = getBreadcrumbs(data).length;
    result.tags = getTagEntries(data).length;
    result.context = Object.keys(data.contexts || {}).length;
    result.stacktrace = getFramesFromData(data).frames.length;
    return result;
}

function updateTabCounts(container) {
    if (!state) return;
    const counts = getTopLevelCounts(state.eventData);
    const setCount = (name, value) => {
        const el = container.querySelector(`[data-tab-count="${name}"]`);
        if (!el) return;
        if (value === null || value === undefined || value === '' || value === 0) {
            el.textContent = '';
        } else {
            el.textContent = String(value);
        }
        el.style.display = el.textContent ? '' : 'none';
    };
    setCount('stacktrace', counts.stacktrace);
    setCount('breadcrumbs', counts.breadcrumbs);
    setCount('tags', counts.tags);
    setCount('context', counts.context);
    setCount('events', state.total);
    const usersCount = state.users.loaded ? state.users.list.length : (state.issue?.users_affected || 0);
    setCount('users', usersCount);
}

function renderCurrentTab(container) {
    if (!state) return;
    const content = container.querySelector('#event-detail-content');
    if (!content) return;

    switch (state.activeTab) {
        case 'events':
            content.innerHTML = renderEventsTabHtml();
            updateTabCounts(container);
            return;
        case 'users':
            content.innerHTML = renderUsersTabHtml();
            updateTabCounts(container);
            return;
        default:
            break;
    }

    if (!state.eventData) {
        if (state.eventLoading) {
            content.innerHTML = loadingHtml('FETCHING_EVENT_PAYLOAD...');
        } else if (state.eventError) {
            content.innerHTML = emptyHtml(state.eventError);
        } else if (state.eventsLoading) {
            content.innerHTML = loadingHtml('FETCHING_EVENTS...');
        } else if (state.events.length === 0) {
            content.innerHTML = emptyHtml(hasActiveFilters() ? 'No events match the current filters.' : 'No events found for this issue.');
        } else if (state.eventsError) {
            content.innerHTML = emptyHtml(state.eventsError);
        } else {
            content.innerHTML = emptyHtml('No event data available.');
        }
        updateTabCounts(container);
        return;
    }

    const data = state.eventData;
    switch (state.activeTab) {
        case 'highlights':
            content.innerHTML = renderHighlightsHtml(data);
            break;
        case 'stacktrace':
            content.innerHTML = renderStackTraceHtml(data);
            break;
        case 'breadcrumbs':
            content.innerHTML = renderBreadcrumbsTabHtml(data);
            break;
        case 'tags':
            content.innerHTML = renderTagsTabHtml(data);
            break;
        case 'context':
            content.innerHTML = renderContextTabHtml(data);
            break;
        case 'json':
            content.innerHTML = renderJsonTabHtml(data);
            break;
        default:
            content.innerHTML = renderHighlightsHtml(data);
    }
    updateTabCounts(container);
}

// ---------------------------------------------------------------------------
// Shared payload helpers
// ---------------------------------------------------------------------------

function getExceptions(data) {
    return Array.isArray(data?.exception?.values) ? data.exception.values.filter(Boolean) : [];
}

function getThreads(data) {
    return Array.isArray(data?.threads?.values) ? data.threads.values.filter(Boolean) : [];
}

function getFramesFromData(data) {
    const exceptions = getExceptions(data);
    const excIdx = Math.min(Math.max(0, state?.stack?.exceptionIndex || 0), Math.max(0, exceptions.length - 1));
    const exception = exceptions[excIdx] || exceptions[0] || null;
    let frames = Array.isArray(exception?.stacktrace?.frames) ? exception.stacktrace.frames : [];
    let source = 'exception';
    let thread = null;

    if (frames.length === 0) {
        const threads = getThreads(data);
        if (threads.length > 0) {
            const withFrames = threads.filter(t => Array.isArray(t?.stacktrace?.frames) && t.stacktrace.frames.length > 0);
            const list = withFrames.length > 0 ? withFrames : threads;
            const tIdx = Math.min(Math.max(0, state?.stack?.threadIndex || 0), Math.max(0, list.length - 1));
            thread = list[tIdx] || null;
            frames = Array.isArray(thread?.stacktrace?.frames) ? thread.stacktrace.frames : [];
            source = 'thread';
        }
    }
    if (!Array.isArray(frames)) frames = [];
    return { frames, exception, thread, source, exceptions, threads: getThreads(data) };
}

function getBreadcrumbs(data) {
    if (Array.isArray(data?.breadcrumbs)) return data.breadcrumbs.filter(Boolean);
    if (Array.isArray(data?.breadcrumbs?.values)) return data.breadcrumbs.values.filter(Boolean);
    return [];
}

function getTagEntries(data) {
    const tags = data?.tags;
    if (!tags) return [];
    if (Array.isArray(tags)) {
        return tags
            .filter(t => t && t.key !== undefined)
            .map(t => ({ key: String(t.key), value: t.value }));
    }
    if (typeof tags === 'object') {
        return Object.entries(tags).map(([key, value]) => ({ key, value }));
    }
    return [];
}

function getPrimaryMessage(data) {
    if (data?.logentry?.formatted) return String(data.logentry.formatted);
    if (typeof data?.logentry?.message === 'string') return data.logentry.message;
    if (typeof data?.message === 'string') return data.message;
    return '';
}

function getPrimaryException(data) {
    const exceptions = getExceptions(data);
    return exceptions[0] || null;
}

function getHandledLabel(data) {
    const exc = getPrimaryException(data);
    const handled = exc?.mechanism?.handled;
    if (handled === false) return 'No (unhandled)';
    if (handled === true) return 'Yes (handled)';
    return 'Unknown';
}

function renderExceptionBoxesHtml(data, compact = false) {
    const exceptions = getExceptions(data);
    if (exceptions.length > 0) {
        const shown = exceptions.slice(0, compact ? 1 : 6);
        return shown.map(exc => {
            const mechanism = exc.mechanism || {};
            const handledBadge = mechanism.handled === false
                ? '<span class="issue-pill issue-pill-error">unhandled</span>'
                : (mechanism.handled === true ? '<span class="issue-pill issue-pill-ok">handled</span>' : '');
            const typeBadge = mechanism.type ? `<span class="issue-pill">${esc(mechanism.type)}</span>` : '';
            const sourceBadge = mechanism.source ? `<span class="issue-pill">${esc(mechanism.source)}</span>` : '';
            const stackFlag = exc.stacktrace ? '' : '<span class="issue-pill issue-pill-muted">no stack trace</span>';
            return `
                <div class="exception-header-box issue-exception-box">
                    <div class="issue-exception-badges">${typeBadge}${sourceBadge}${handledBadge}${stackFlag}</div>
                    <h4>${esc(exc.type || 'Error')}</h4>
                    <p>${esc(exc.value || 'No details provided')}</p>
                </div>
            `;
        }).join('') + (exceptions.length > shown.length ? `<div class="issue-more-note">+ ${exceptions.length - shown.length} more exception(s) in the chain</div>` : '');
    }
    const msg = getPrimaryMessage(data);
    if (msg) {
        return `
            <div class="exception-header-box issue-exception-box">
                <div class="issue-exception-badges"><span class="issue-pill issue-pill-muted">message event</span></div>
                <h4>Message</h4>
                <p style="white-space: pre-wrap;">${esc(msg)}</p>
            </div>
        `;
    }
    return '';
}

function renderKvRows(rows) {
    const filtered = rows.filter(r => r && r[1] !== undefined && r[1] !== null && String(r[1]).trim() !== '');
    if (filtered.length === 0) return '<div class="issue-muted">No metadata available.</div>';
    return `
        <div class="issue-kv-grid">
            ${filtered.map(([label, value]) => `
                <div class="issue-kv">
                    <div class="issue-kv-label">${esc(label)}</div>
                    <div class="issue-kv-value">${value}</div>
                </div>
            `).join('')}
        </div>
    `;
}

function renderCompactFrames(frames, limit = 3) {
    if (!Array.isArray(frames) || frames.length === 0) return '';
    const crash = frames[frames.length - 1];
    const slice = frames.slice(-limit);
    const ordered = [...slice].reverse();
    return ordered.map(frame => {
        const isCrash = frame === crash;
        return `
            <div class="issue-compact-frame ${isCrash ? 'is-crash' : ''}">
                <span class="issue-compact-func">${esc(frame.function || 'anonymous')}</span>
                ${frame.in_app ? '<span class="in-app-badge">in-app</span>' : ''}
                ${isCrash ? '<span class="crash-badge">crash</span>' : ''}
                <span class="issue-compact-file">${esc(frame.filename || 'unknown')}:${esc(frame.lineno || 0)}</span>
            </div>
        `;
    }).join('');
}

// ---------------------------------------------------------------------------
// Highlights tab
// ---------------------------------------------------------------------------

function renderHighlightsHtml(data) {
    const exceptions = getExceptions(data);
    const stackInfo = getFramesFromData(data);
    const breadcrumbs = getBreadcrumbs(data);
    const tagEntries = getTagEntries(data);
    const message = getPrimaryMessage(data);

    const user = data.user && typeof data.user === 'object' ? data.user : null;
    const userRows = [];
    if (user) {
        if (user.id) userRows.push(['User ID', esc(user.id)]);
        if (user.username) userRows.push(['Username', esc(user.username)]);
        if (user.email) userRows.push(['Email', esc(maskSensitive('email', user.email))]);
        if (user.ip_address) userRows.push(['IP Address', `<span class="issue-mono">${esc(user.ip_address)}</span>`]);
        if (user.segment) userRows.push(['Segment', esc(user.segment)]);
    }

    const request = data.request && typeof data.request === 'object' ? data.request : null;
    let requestHtml = '';
    if (request) {
        const reqRows = [];
        if (request.method) reqRows.push(['Method', `<span class="issue-mono">${esc(request.method)}</span>`]);
        if (request.url) reqRows.push(['URL', `<span class="issue-mono issue-break">${esc(request.url)}</span>`]);
        if (request.query_string) reqRows.push(['Query String', `<span class="issue-mono issue-break">${esc(typeof request.query_string === 'string' ? request.query_string : safeMaskedValue('query', request.query_string))}</span>`]);
        if (request.fragment) reqRows.push(['Fragment', esc(request.fragment)]);
        if (request.env && typeof request.env === 'object' && request.env.REMOTE_ADDR) {
            reqRows.push(['Remote Address', `<span class="issue-mono">${esc(request.env.REMOTE_ADDR)}</span>`]);
        }
        if (request.data !== undefined && request.data !== null && String(request.data) !== '') {
            const reqData = typeof request.data === 'object' ? JSON.stringify(request.data, null, 2) : String(request.data);
            reqRows.push(['Data', `<pre class="issue-inline-pre">${esc(truncate(reqData, 4000))}</pre>`]);
        }
        const headers = request.headers && typeof request.headers === 'object' ? request.headers : null;
        if (headers && Object.keys(headers).length > 0) {
            const rows = Object.entries(headers).map(([k, v]) => `
                <div class="issue-header-row">
                    <span class="issue-header-key">${esc(k)}</span>
                    <span class="issue-header-val">${esc(safeMaskedValue(k, v))}</span>
                </div>
            `).join('');
            reqRows.push(['Headers', `<details class="issue-details"><summary>${Object.keys(headers).length} headers</summary><div class="issue-headers-list">${rows}</div></details>`]);
        }
        if (reqRows.length > 0) {
            requestHtml = `
                <div class="card issue-card">
                    <div class="card-header">Request</div>
                    <div class="issue-card-body">${renderKvRows(reqRows)}</div>
                </div>
            `;
        }
    }

    const device = data.contexts?.device || {};
    const osCtx = data.contexts?.os || {};
    const browserCtx = data.contexts?.browser || {};
    const gpuCtx = data.contexts?.gpu || {};
    const runtimeCtx = data.contexts?.runtime || {};
    const sdk = data.sdk || {};
    const mem = Number(device.memory_size);
    const memoryLabel = Number.isFinite(mem) && mem > 0 ? (mem >= 1024 ** 3 ? (mem / 1024 ** 3).toFixed(1) + ' GB' : (mem / 1024 ** 2).toFixed(0) + ' MB') : '';
    const formatNameVersion = (ctx) => {
        if (!ctx) return '';
        const parts = [ctx.name || ctx.family || ctx.model, ctx.version || ctx.build].filter(Boolean);
        return parts.join(' ');
    };

    const tiles = [
        ['CPU', device.cpu_description || device.processor_description || device.model || ''],
        ['GPU', gpuCtx.name || ''],
        ['RAM', memoryLabel],
        ['Screen', device.screen_resolution || ''],
        ['OS', formatNameVersion(osCtx) || data.os || ''],
        ['Browser', formatNameVersion(browserCtx) || data.browser || ''],
        ['Runtime', formatNameVersion(runtimeCtx)],
        ['SDK', formatNameVersion(sdk)],
        ['Architecture', device.arch || osCtx.arch || ''],
        ['Device', [device.family, device.model].filter(Boolean).join(' ')],
        ['Orientation', device.orientation || ''],
        ['Thread', device.is_sidecar ? 'Background thread' : 'Main thread'],
    ].filter(([, value]) => String(value || '').trim() !== '');

    const overviewRows = [];
    overviewRows.push(['Event ID', `<span class="issue-mono">${esc(data.id || '—')}</span>`]);
    overviewRows.push(['Timestamp', esc(fmtDateTime(data.timestamp))]);
    if (data.event_type) overviewRows.push(['Event Type', esc(data.event_type)]);
    overviewRows.push(['Level', `<span class="issue-pill issue-pill-level issue-pill-level-${esc(String(data.level || 'error').toLowerCase())}">${esc(data.level || 'error')}</span>`]);
    overviewRows.push(['Handled', esc(getHandledLabel(data))]);
    if (data.environment) overviewRows.push(['Environment', esc(data.environment)]);
    if (data.release) overviewRows.push(['Release', esc(data.release)]);
    if (data.dist) overviewRows.push(['Distribution', esc(data.dist)]);
    if (data.transaction) overviewRows.push(['Transaction', `<span class="issue-mono">${esc(data.transaction)}</span>`]);
    if (data.platform) overviewRows.push(['Platform', esc(data.platform)]);
    if (data.server_name) overviewRows.push(['Server Name', esc(data.server_name)]);
    if (data.logger) overviewRows.push(['Logger', esc(data.logger)]);
    if (data.site) overviewRows.push(['Site', esc(data.site)]);
    if (Array.isArray(data.fingerprint) && data.fingerprint.length > 0) {
        overviewRows.push(['Fingerprint', `<span class="issue-mono issue-break">${esc(data.fingerprint.join(', '))}</span>`]);
    }
    if (user) {
        const userLabel = user.email || user.username || user.id || '';
        if (userLabel) overviewRows.push(['User', esc(userLabel)]);
        if (user.ip_address) overviewRows.push(['User IP', `<span class="issue-mono">${esc(user.ip_address)}</span>`]);
    }
    if (request?.url && !requestHtml) {
        overviewRows.push(['URL', `<span class="issue-mono issue-break">${esc(request.url)}</span>`]);
    }
    if (data.culprit) overviewRows.push(['Culprit', `<span class="issue-mono issue-break">${esc(data.culprit)}</span>`]);
    if (data.message && !message) overviewRows.push(['Message', esc(data.message)]);

    const extraEntries = data.extra && typeof data.extra === 'object' ? Object.entries(data.extra) : [];

    const quickChips = [];
    if (stackInfo.frames.length > 0) quickChips.push(`<button class="issue-quick-chip" data-action="tab" data-tab="stacktrace">Stack Trace · ${stackInfo.frames.length} frames</button>`);
    if (breadcrumbs.length > 0) quickChips.push(`<button class="issue-quick-chip" data-action="tab" data-tab="breadcrumbs">Breadcrumbs · ${breadcrumbs.length}</button>`);
    if (tagEntries.length > 0) quickChips.push(`<button class="issue-quick-chip" data-action="tab" data-tab="tags">Tags · ${tagEntries.length}</button>`);
    if (Object.keys(data.contexts || {}).length > 0) quickChips.push(`<button class="issue-quick-chip" data-action="tab" data-tab="context">Context · ${Object.keys(data.contexts).length}</button>`);
    quickChips.push('<button class="issue-quick-chip" data-action="tab" data-tab="json">Raw JSON</button>');

    const previewTags = [...tagEntries].sort((a, b) => a.key.localeCompare(b.key)).slice(0, 8);
    const previewBreadcrumbs = breadcrumbs.slice(-5);

    const sideCards = [
        userRows.length > 0 ? `
            <div class="card issue-card">
                <div class="card-header">User</div>
                <div class="issue-card-body">${renderKvRows(userRows)}</div>
            </div>
        ` : '',
        previewTags.length > 0 ? `
            <div class="card issue-card">
                <div class="card-header">
                    <span>Tags</span>
                    <button class="btn issue-small-btn" data-action="tab" data-tab="tags">View all ${tagEntries.length}</button>
                </div>
                <div class="issue-card-body">
                    <div class="issue-tag-chips">
                        ${previewTags.map(({ key, value }) => `
                            <span class="issue-tag-chip" title="${escapeAttr(key)} = ${escapeAttr(safeMaskedValue(key, value))}">
                                <span class="issue-tag-key">${esc(key)}</span>
                                <span class="issue-tag-val">${esc(truncate(safeMaskedValue(key, value), 48))}</span>
                            </span>
                        `).join('')}
                    </div>
                </div>
            </div>
        ` : '',
        extraEntries.length > 0 ? `
            <div class="card issue-card">
                <div class="card-header">Additional Data</div>
                <div class="issue-card-body">
                    ${renderKvRows(extraEntries.map(([k, v]) => [k, formatContextValue(k, v, true)]))}
                </div>
            </div>
        ` : '',
    ].filter(Boolean).join('');

    return `
        <div class="issue-tab-body">
            ${renderExceptionBoxesHtml(data)}
            <div class="issue-quick-row">${quickChips.join('')}</div>

            <div class="issue-highlight-grid ${sideCards ? '' : 'issue-highlight-grid--single'}">
                <div class="issue-highlight-main">
                    <div class="card issue-card">
                        <div class="card-header">Event Overview</div>
                        <div class="issue-card-body">${renderKvRows(overviewRows)}</div>
                    </div>

                    ${tiles.length > 0 ? `
                        <div class="card issue-card">
                            <div class="card-header">Equipment &amp; System Info</div>
                            <div class="issue-card-body">
                                <div class="issue-tile-grid">
                                    ${tiles.map(([label, value]) => `
                                        <div class="issue-tile">
                                            <div class="issue-tile-label">${esc(label)}</div>
                                            <div class="issue-tile-value">${esc(value)}</div>
                                        </div>
                                    `).join('')}
                                </div>
                            </div>
                        </div>
                    ` : ''}

                    ${requestHtml}

                    ${stackInfo.frames.length > 0 ? `
                        <div class="card issue-card">
                            <div class="card-header">
                                <span>Stack Trace Preview</span>
                                <button class="btn issue-small-btn" data-action="tab" data-tab="stacktrace">Open full stack trace</button>
                            </div>
                            <div class="issue-card-body">
                                ${renderCompactFrames(stackInfo.frames, 3)}
                            </div>
                        </div>
                    ` : ''}

                    ${previewBreadcrumbs.length > 0 ? `
                        <div class="card issue-card">
                            <div class="card-header">
                                <span>Recent Breadcrumbs</span>
                                <button class="btn issue-small-btn" data-action="tab" data-tab="breadcrumbs">View all ${breadcrumbs.length}</button>
                            </div>
                            <div class="issue-card-body issue-preview-list">
                                ${previewBreadcrumbs.map(b => `
                                    <div class="issue-preview-bc">
                                        <span class="issue-preview-bc-time">${esc(fmtTime(b.timestamp))}</span>
                                        <span class="issue-pill issue-pill-level-${esc(String(b.level || 'info').toLowerCase())}">${esc(b.level || 'info')}</span>
                                        <span class="issue-preview-bc-cat">${esc(b.category || b.type || 'default')}</span>
                                        <span class="issue-preview-bc-msg">${esc(truncate(b.message || '', 140))}</span>
                                    </div>
                                `).join('')}
                            </div>
                        </div>
                    ` : ''}
                </div>

                ${sideCards ? `<aside class="issue-highlight-side">${sideCards}</aside>` : ''}
            </div>

            ${exceptions.length === 0 && !message && stackInfo.frames.length === 0 && breadcrumbs.length === 0 && tagEntries.length === 0 && tiles.length === 0 && !requestHtml ? emptyHtml('This event has no additional metadata.') : ''}
        </div>
    `;
}

// ---------------------------------------------------------------------------
// Stack trace tab
// ---------------------------------------------------------------------------

function getGithubUrl(githubRepo, filename, lineno) {
    if (!githubRepo || !filename) return null;
    let cleanPath = String(filename)
        .replace(/^(app|webpack|file):\/\/\//, '')
        .replace(/^[a-zA-Z]:\\/, '')
        .replace(/\\/g, '/');
    const safePath = cleanPath.split('/')
        .filter(seg => seg && seg !== '.' && seg !== '..')
        .map(seg => encodeURIComponent(seg))
        .join('/');
    const safeRepo = String(githubRepo).split('/')
        .filter(seg => seg && seg !== '.' && seg !== '..')
        .map(seg => encodeURIComponent(seg))
        .join('/');
    const lineNum = Number.isFinite(Number(lineno)) ? Math.max(1, Math.trunc(Number(lineno))) : 1;
    return safeUrl(`https://github.com/${safeRepo}/blob/main/${safePath}#L${lineNum}`) || null;
}

function computeStackView(data) {
    const info = getFramesFromData(data);
    const frames = info.frames;
    const crashFrame = frames.length > 0 ? frames[frames.length - 1] : null;
    const ordered = [...frames];
    if (state.stack.order === 'newest') ordered.reverse();
    const query = String(state.stack.frameQuery || '').trim().toLowerCase();
    const filtered = ordered.filter(frame => {
        if (state.stack.inAppOnly && !frame.in_app) return false;
        if (!query) return true;
        const hay = `${frame.function || ''} ${frame.filename || ''} ${frame.module || ''} ${frame.package || ''}`.toLowerCase();
        return hay.includes(query);
    });
    return { info, frames, ordered, filtered, crashFrame, totalFrames: ordered.length, query };
}

function stackSummaryText(view) {
    if (view.frames.length === 0) return 'No stack frames';
    if (view.filtered.length === view.totalFrames) {
        return `${view.totalFrames} frame${view.totalFrames === 1 ? '' : 's'}`;
    }
    return `${view.filtered.length} of ${view.totalFrames} frames`;
}

function renderStackTraceHtml(data) {
    const info = getFramesFromData(data);
    const exceptions = info.exceptions;
    const threads = getThreads(data);
    const withFramesThreads = threads.filter(t => Array.isArray(t?.stacktrace?.frames) && t.stacktrace.frames.length > 0);
    const view = computeStackView(data);

    const exceptionSelect = exceptions.length > 1 ? `
        <label class="issue-control-label">Exception
            <select class="issue-select" data-stack-exception>
                ${exceptions.map((exc, i) => `<option value="${i}"${i === state.stack.exceptionIndex ? ' selected' : ''}>#${i + 1} ${esc(exc.type || 'Error')}${exc.value ? ': ' + esc(truncate(exc.value, 60)) : ''}${exc.stacktrace?.frames?.length ? ` (${exc.stacktrace.frames.length} frames)` : ''}</option>`).join('')}
            </select>
        </label>
    ` : '';

    const threadSelect = (info.source === 'thread' || withFramesThreads.length > 1) && threads.length > 0 ? `
        <label class="issue-control-label">Thread
            <select class="issue-select" data-stack-thread>
                ${(withFramesThreads.length > 0 ? withFramesThreads : threads).map((t, i) => `<option value="${i}"${i === state.stack.threadIndex ? ' selected' : ''}>${esc(t.name || t.id || ('Thread ' + (i + 1)))}${t.stacktrace?.frames?.length ? ` (${t.stacktrace.frames.length} frames)` : ''}</option>`).join('')}
            </select>
        </label>
    ` : '';

    return `
        <div class="issue-tab-body">
            ${renderExceptionBoxesHtml(data)}
            <div class="card issue-card" style="padding: 0;">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Stack Trace</div>
                        <div class="issue-panel-sub" id="stack-frames-summary">${esc(stackSummaryText(view))}</div>
                    </div>
                    <div class="issue-stack-controls">
                        ${exceptionSelect}
                        ${threadSelect}
                        <input class="issue-input issue-stack-search" type="search" placeholder="Filter frames by function/file…" data-stack-search value="${escapeAttr(state.stack.frameQuery || '')}" autocomplete="off">
                        <div class="stacktrace-toggle">
                            <button class="toggle-btn ${state.stack.order === 'newest' ? 'active' : ''}" data-action="stack-order" data-order="newest">Newest First</button>
                            <button class="toggle-btn ${state.stack.order === 'oldest' ? 'active' : ''}" data-action="stack-order" data-order="oldest">Oldest First</button>
                        </div>
                        <div class="stacktrace-toggle">
                            <button class="toggle-btn ${state.stack.inAppOnly ? 'active' : ''}" data-action="stack-toggle" data-key="inAppOnly" title="Show only in-app frames">In-app only</button>
                            <button class="toggle-btn ${state.stack.showContext ? 'active' : ''}" data-action="stack-toggle" data-key="showContext" title="Toggle source context lines">Code context</button>
                        </div>
                    </div>
                </div>
                <div id="stack-frames" class="issue-stack-frames">
                    ${renderStackFramesInnerHtml(data, view)}
                </div>
            </div>
        </div>
    `;
}

function renderStackFramesInnerHtml(data, precomputedView = null) {
    const view = precomputedView || computeStackView(data);
    const frames = view.frames;
    if (frames.length === 0) {
        return `
            <div class="issue-empty-block">
                This event was sent without a stack trace (message event).<br>
                <span class="issue-subtle">Include stack frames in the payload or attach an Error object to see them here.</span>
            </div>
        `;
    }

    const crashFrame = view.crashFrame;
    const project = (store.projects || []).find(p => p.id === state.projectId);
    const githubRepo = project ? project.github_repo : null;
    const ordered = view.ordered;
    const totalFrames = view.totalFrames;
    const query = view.query;
    const filtered = view.filtered;

    if (state.stack.inAppOnly && filtered.length === 0) {
        return `<div class="issue-empty-block">No in-app frames match. <button class="btn issue-small-btn" data-action="stack-toggle" data-key="inAppOnly">Show all frames</button></div>`;
    }
    if (query && filtered.length === 0) {
        return `<div class="issue-empty-block">No frames match “${esc(state.stack.frameQuery)}”.</div>`;
    }

    return `
        <div class="stacktrace-container">
            ${filtered.map(frame => {
                const isCrash = frame === crashFrame;
                const origIndex = frames.indexOf(frame);
                const cleanFilename = frame.filename || 'unknown';
                const githubUrl = githubRepo ? getGithubUrl(githubRepo, cleanFilename, frame.lineno) : null;
                const fileDisplayHtml = githubUrl
                    ? `<a href="${escapeAttr(githubUrl)}" target="_blank" rel="noopener noreferrer" class="issue-frame-link" title="Open in GitHub">
                            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" style="flex-shrink:0;"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6M15 3h6v6M10 14L21 3"/></svg>
                            ${esc(cleanFilename)}:${esc(frame.lineno || '0')}${frame.colno ? ':' + esc(frame.colno) : ''}
                       </a>`
                    : `${esc(cleanFilename)}:${esc(frame.lineno || '0')}${frame.colno ? ':' + esc(frame.colno) : ''}`;

                const snippetVisible = state.stack.showContext && frame.context_line;
                const snippetHtml = snippetVisible ? `
                    <div class="code-snippet">${[
                        ...(frame.pre_context || []).map((l, i) => `<div class="code-line"><span class="line-num">${esc((Number(frame.lineno) || 0) - ((frame.pre_context || []).length - i))}</span>${esc(l)}</div>`),
                        `<div class="code-line active"><span class="line-num">${esc(frame.lineno)}</span>${esc(frame.context_line)}</div>`,
                        ...(frame.post_context || []).map((l, i) => `<div class="code-line"><span class="line-num">${esc((Number(frame.lineno) || 0) + i + 1)}</span>${esc(l)}</div>`),
                    ].join('')}</div>
                ` : '';

                const vars = frame.vars && typeof frame.vars === 'object' && Object.keys(frame.vars).length > 0
                    ? `<details class="issue-details issue-frame-vars"><summary>Local variables (${Object.keys(frame.vars).length})</summary><pre class="issue-json-pre">${esc(JSON.stringify(frame.vars, null, 2))}</pre></details>`
                    : '';

                return `
                    <div class="stacktrace-frame ${isCrash ? 'is-crash' : ''}">
                        <div class="frame-header">
                            <div class="issue-frame-main">
                                <span class="issue-frame-index" title="Frame index">#${origIndex}</span>
                                <span class="frame-func">${esc(frame.function || 'anonymous')}</span>
                                <div class="frame-badges">
                                    ${frame.in_app ? '<span class="in-app-badge">in-app</span>' : '<span class="issue-pill issue-pill-muted">library</span>'}
                                    ${frame.package ? `<span class="issue-pill">${esc(frame.package)}</span>` : ''}
                                    ${frame.module ? `<span class="issue-pill">${esc(frame.module)}</span>` : ''}
                                    ${isCrash ? '<span class="crash-badge">crash</span>' : ''}
                                </div>
                            </div>
                            <span class="frame-file">${fileDisplayHtml}</span>
                        </div>
                        ${snippetHtml}
                        ${vars}
                    </div>
                `;
            }).join('')}
        </div>
    `;
}

function refreshStackFrames(container) {
    const el = container.querySelector('#stack-frames');
    if (!el || !state?.eventData) return;
    const view = computeStackView(state.eventData);
    el.innerHTML = renderStackFramesInnerHtml(state.eventData, view);
    const summaryEl = container.querySelector('#stack-frames-summary');
    if (summaryEl) summaryEl.textContent = stackSummaryText(view);
}

function setStackOrder(container, order) {
    if (!state) return;
    state.stack.order = order === 'oldest' ? 'oldest' : 'newest';
    window.stackTraceOrder = state.stack.order;
    renderCurrentTab(container);
}

// ---------------------------------------------------------------------------
// Breadcrumbs tab
// ---------------------------------------------------------------------------

function getFilteredBreadcrumbs(data) {
    const all = getBreadcrumbs(data);
    const levelFilter = String(state.breadcrumbs.level || 'all').toLowerCase();
    const category = String(state.breadcrumbs.category || '');
    const q = String(state.breadcrumbs.search || '').trim().toLowerCase();

    let items = all.filter(b => {
        const level = String(b?.level || 'info').toLowerCase();
        if (levelFilter !== 'all' && level !== levelFilter) return false;
        if (category && String(b?.category || 'default') !== category) return false;
        if (q) {
            const hay = `${b?.message || ''} ${b?.category || ''} ${b?.type || ''} ${b?.level || ''} ${b?.data ? JSON.stringify(b.data) : ''}`.toLowerCase();
            if (!hay.includes(q)) return false;
        }
        return true;
    });
    if (state.breadcrumbs.order === 'newest') items = [...items].reverse();
    return items;
}

function renderBreadcrumbsListHtml(data) {
    const filtered = getFilteredBreadcrumbs(data);
    if (filtered.length === 0) {
        return '<div class="issue-empty-block">No breadcrumbs match the current filters.</div>';
    }
    return filtered.map(b => {
        const level = String(b.level || 'info').toLowerCase();
        const timestamp = b.timestamp !== undefined ? fmtTime(b.timestamp) : '';
        const hasData = b.data && typeof b.data === 'object' && Object.keys(b.data).length > 0;
        let dataHtml = '';
        if (hasData && state.breadcrumbs.showData) {
            const masked = maskStructuredValue('', b.data);
            dataHtml = `<pre class="issue-inline-pre issue-bc-data">${esc(JSON.stringify(masked, null, 2))}</pre>`;
        }
        return `
            <div class="breadcrumb-item issue-bc-item">
                <div class="breadcrumb-time">${esc(timestamp || '...')}</div>
                <div class="issue-bc-badges">
                    <span class="issue-pill issue-pill-level issue-pill-level-${escapeAttr(level)}">${esc(level)}</span>
                    ${b.type ? `<span class="issue-pill issue-pill-muted">${esc(b.type)}</span>` : ''}
                    <span class="breadcrumb-type">${esc(b.category || 'default')}</span>
                </div>
                <div class="breadcrumb-msg">${esc(b.message || '')}${dataHtml}</div>
            </div>
        `;
    }).join('');
}

function renderBreadcrumbsTabHtml(data) {
    const all = getBreadcrumbs(data);
    const levels = ['all', 'error', 'warning', 'info', 'debug'];
    const levelCounts = { all: all.length, error: 0, warning: 0, info: 0, debug: 0 };
    const categoryCounts = new Map();
    for (const b of all) {
        const level = String(b?.level || 'info').toLowerCase();
        if (level in levelCounts && level !== 'all') levelCounts[level]++;
        const cat = String(b?.category || 'default');
        categoryCounts.set(cat, (categoryCounts.get(cat) || 0) + 1);
    }
    const categories = [...categoryCounts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    const activeLevel = String(state.breadcrumbs.level || 'all').toLowerCase();
    const filteredCount = getFilteredBreadcrumbs(data).length;

    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Breadcrumbs</div>
                        <div class="issue-panel-sub" id="breadcrumbs-count">${filteredCount} of ${all.length} breadcrumb${all.length === 1 ? '' : 's'}</div>
                    </div>
                    <div class="issue-stack-controls">
                        <div class="stacktrace-toggle">
                            ${levels.map(level => `<button class="toggle-btn ${activeLevel === level ? 'active' : ''}" data-action="bc-level" data-level="${level}">${level === 'all' ? 'All' : level.charAt(0).toUpperCase() + level.slice(1)} (${levelCounts[level]})</button>`).join('')}
                        </div>
                        <select class="issue-select" data-bc-category aria-label="Breadcrumb category">
                            <option value="">All categories</option>
                            ${categories.map(([cat, count]) => `<option value="${escapeAttr(cat)}"${cat === state.breadcrumbs.category ? ' selected' : ''}>${escapeHtml(truncate(cat, 32))} (${count})</option>`).join('')}
                        </select>
                        <input class="issue-input" type="search" placeholder="Search breadcrumbs…" data-bc-search value="${escapeAttr(state.breadcrumbs.search || '')}" autocomplete="off">
                        <div class="stacktrace-toggle">
                            <button class="toggle-btn ${state.breadcrumbs.order === 'oldest' ? 'active' : ''}" data-action="bc-order">Oldest first</button>
                            <button class="toggle-btn ${state.breadcrumbs.order === 'newest' ? 'active' : ''}" data-action="bc-order">Newest first</button>
                        </div>
                        <button class="toggle-btn ${state.breadcrumbs.showData ? 'active' : ''}" data-action="bc-data-toggle" style="border: 1px solid var(--border); border-radius: 6px; padding: 6px 12px;">Data JSON</button>
                    </div>
                </div>
                ${all.length === 0 ? '<div class="issue-empty-block">No breadcrumbs available for this event.</div>' : `<div class="breadcrumb-list" id="breadcrumbs-list">${renderBreadcrumbsListHtml(data)}</div>`}
            </div>
        </div>
    `;
}

function refreshBreadcrumbList(container) {
    if (!state?.eventData) return;
    const listEl = container.querySelector('#breadcrumbs-list');
    const countEl = container.querySelector('#breadcrumbs-count');
    const all = getBreadcrumbs(state.eventData);
    const filtered = getFilteredBreadcrumbs(state.eventData);
    if (countEl) countEl.textContent = `${filtered.length} of ${all.length} breadcrumb${all.length === 1 ? '' : 's'}`;
    if (listEl) listEl.innerHTML = renderBreadcrumbsListHtml(state.eventData);
}

// ---------------------------------------------------------------------------
// Tags tab
// ---------------------------------------------------------------------------

function getFilteredTags(data) {
    const q = String(state.tags.search || '').trim().toLowerCase();
    return getTagEntries(data)
        .slice()
        .sort((a, b) => a.key.localeCompare(b.key))
        .filter(({ key, value }) => {
            if (!q) return true;
            const valStr = typeof value === 'object' ? JSON.stringify(value) : String(value ?? '');
            return key.toLowerCase().includes(q) || valStr.toLowerCase().includes(q) || safeMaskedValue(key, value).toLowerCase().includes(q);
        });
}

function renderTagsGridHtml(data) {
    const filtered = getFilteredTags(data);
    if (filtered.length === 0) {
        return '<div class="issue-empty-block">No tags match the current filter.</div>';
    }
    return `
        <div class="context-grid-sentry issue-tags-grid">
            ${filtered.map(({ key, value }) => `
                <div class="context-card">
                    <div class="context-header">${esc(key.toUpperCase())}</div>
                    <div class="context-row">
                        <span class="context-key">Value</span>
                        <span class="context-val">${esc(safeMaskedValue(key, value))}</span>
                    </div>
                </div>
            `).join('')}
        </div>
    `;
}

function renderTagsTabHtml(data) {
    const all = getTagEntries(data);
    const filtered = getFilteredTags(data);
    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Tags</div>
                        <div class="issue-panel-sub" id="tags-count">${filtered.length} of ${all.length} tag${all.length === 1 ? '' : 's'}</div>
                    </div>
                    <div class="issue-stack-controls">
                        <input class="issue-input" type="search" placeholder="Filter tags by key or value…" data-tags-search value="${escapeAttr(state.tags.search || '')}" autocomplete="off">
                    </div>
                </div>
                <div id="tags-grid-body">
                    ${all.length === 0 ? '<div class="issue-empty-block">No tags captured for this event.</div>' : renderTagsGridHtml(data)}
                </div>
            </div>
        </div>
    `;
}

function refreshTagsGrid(container) {
    if (!state?.eventData) return;
    const el = container.querySelector('#tags-grid-body');
    const countEl = container.querySelector('#tags-count');
    const all = getTagEntries(state.eventData);
    const filtered = getFilteredTags(state.eventData);
    if (countEl) countEl.textContent = `${filtered.length} of ${all.length} tag${all.length === 1 ? '' : 's'}`;
    if (el) el.innerHTML = renderTagsGridHtml(state.eventData);
}

// ---------------------------------------------------------------------------
// Context tab
// ---------------------------------------------------------------------------

function renderContextBodyHtml(data) {
    const contexts = data.contexts && typeof data.contexts === 'object' ? data.contexts : {};
    const entries = Object.entries(contexts);
    if (entries.length === 0) {
        return '<div class="issue-empty-block">No context data captured for this event.</div>';
    }
    const q = String(state.context.search || '').trim().toLowerCase();

    const matchingCards = entries.map(([key, val]) => {
        const title = formatContextKey(key);
        const rows = val && typeof val === 'object' && !Array.isArray(val) ? Object.entries(val) : [['value', val]];
        if (!q) return { key, title, val, rows: null };
        const titleMatches = title.toLowerCase().includes(q) || key.toLowerCase().includes(q);
        const matchingRows = rows.filter(([k, v]) => {
            const valStr = typeof v === 'object' ? JSON.stringify(v) : String(v ?? '');
            return String(k).toLowerCase().includes(q) || valStr.toLowerCase().includes(q) || formatContextKey(k).toLowerCase().includes(q);
        });
        if (!titleMatches && matchingRows.length === 0) return null;
        return { key, title, val, rows: titleMatches ? null : matchingRows };
    }).filter(Boolean);

    if (matchingCards.length === 0) {
        return `<div class="issue-empty-block">No context keys match “${esc(state.context.search)}”.</div>`;
    }

    if (state.context.raw) {
        return `
            <div class="context-grid-sentry">
                ${matchingCards.map(card => `
                    <div class="context-card">
                        <div class="context-header">${esc(card.title)}</div>
                        <div style="padding: 12px;">
                            <pre class="issue-json-pre issue-context-pre">${esc(JSON.stringify(card.val, null, 2))}</pre>
                        </div>
                    </div>
                `).join('')}
            </div>
        `;
    }

    return `
        <div class="context-grid-sentry">
            ${matchingCards.map(card => {
                const rows = card.rows || (card.val && typeof card.val === 'object' && !Array.isArray(card.val) ? Object.entries(card.val) : [['value', card.val]]);
                return `
                    <div class="context-card">
                        <div class="context-header">${esc(card.title)}</div>
                        ${rows.map(([k, v]) => `
                            <div class="context-row">
                                <span class="context-key">${esc(formatContextKey(k))}</span>
                                <span class="context-val">${formatContextValue(k, v)}</span>
                            </div>
                        `).join('')}
                    </div>
                `;
            }).join('')}
        </div>
    `;
}

function renderContextTabHtml(data) {
    const contexts = data.contexts && typeof data.contexts === 'object' ? data.contexts : {};
    const total = Object.keys(contexts).length;
    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Context</div>
                        <div class="issue-panel-sub">${total} context section${total === 1 ? '' : 's'}</div>
                    </div>
                    <div class="issue-stack-controls">
                        <input class="issue-input" type="search" placeholder="Filter context keys or values…" data-context-search value="${escapeAttr(state.context.search || '')}" autocomplete="off">
                        <div class="stacktrace-toggle">
                            <button class="toggle-btn ${!state.context.raw ? 'active' : ''}" data-action="context-raw-toggle">Formatted</button>
                            <button class="toggle-btn ${state.context.raw ? 'active' : ''}" data-action="context-raw-toggle">Raw JSON</button>
                        </div>
                    </div>
                </div>
                <div id="context-body">
                    ${renderContextBodyHtml(data)}
                </div>
            </div>
        </div>
    `;
}

function refreshContextBody(container) {
    if (!state?.eventData) return;
    const el = container.querySelector('#context-body');
    if (el) el.innerHTML = renderContextBodyHtml(state.eventData);
}

// ---------------------------------------------------------------------------
// Events tab
// ---------------------------------------------------------------------------

function renderEventsTabHtml() {
    if (state.eventsLoading) {
        return loadingHtml('FETCHING_EVENTS...');
    }
    if (state.eventsError) {
        return emptyHtml(state.eventsError);
    }
    if (state.events.length === 0) {
        return emptyHtml(hasActiveFilters() ? 'No events match the current filters.' : 'No events found for this issue.');
    }

    const rows = state.events.map(ev => {
        const selected = ev.id === state.selectedEventId;
        return `
            <tr class="issue-event-row ${selected ? 'selected' : ''}" data-action="select-event" data-event-id="${escapeAttr(ev.id)}" title="Open event ${escapeAttr(ev.id)}">
                <td class="issue-mono issue-nowrap">${esc(fmtDateTime(ev.timestamp))}</td>
                <td class="issue-mono issue-event-id-cell">${esc(ev.id)}</td>
                <td>${esc(ev.environment || '—')}</td>
                <td>${esc(ev.release_version || '—')}</td>
                <td>${esc(ev.os || '—')}</td>
                <td>${esc(ev.browser || '—')}</td>
                <td>${esc(ev.region || '—')}</td>
                <td class="issue-mono">${esc(ev.ip_address || '—')}</td>
            </tr>
        `;
    }).join('');

    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Events</div>
                        <div class="issue-panel-sub">Showing ${state.events.length} of ${state.total} matching event${state.total === 1 ? '' : 's'}${state.total !== state.allTotal ? ` (${state.allTotal} total)` : ''}. Click a row to open it.</div>
                    </div>
                    <div class="issue-stack-controls">
                        ${hasActiveFilters() ? '<button class="btn issue-small-btn" data-action="reset-filters">Clear filters</button>' : ''}
                    </div>
                </div>
                <div class="issue-table-wrap">
                    <table class="issue-table issue-events-table">
                        <thead>
                            <tr>
                                <th>Timestamp</th>
                                <th>Event ID</th>
                                <th>Environment</th>
                                <th>Release</th>
                                <th>OS</th>
                                <th>Browser</th>
                                <th>Region</th>
                                <th>IP</th>
                            </tr>
                        </thead>
                        <tbody>${rows}</tbody>
                    </table>
                </div>
                ${state.hasMore ? `
                    <div class="issue-load-more">
                        <button class="btn issue-small-btn" data-action="load-more-events" ${state.eventsLoadingMore ? 'disabled' : ''}>${state.eventsLoadingMore ? 'Loading…' : `Load more (${state.total - state.events.length} remaining)`}</button>
                    </div>
                ` : ''}
            </div>
        </div>
    `;
}

// ---------------------------------------------------------------------------
// Users tab
// ---------------------------------------------------------------------------

async function loadUsers(container) {
    const myState = state;
    if (!myState || myState.users.loading) return;
    myState.users.loading = true;
    myState.users.error = null;
    renderCurrentTab(container);
    let list = null;
    let error = null;
    try {
        const res = await api(`/api/projects/${encodeURIComponent(myState.projectId)}/issues/${encodeURIComponent(myState.issueId)}/users`);
        if (res.status === 200 && Array.isArray(res.data)) list = res.data;
        else error = res.error || `Failed to load users (${res.status})`;
    } catch (err) {
        error = 'Failed to load users';
        console.error('Failed to load affected users:', err);
    }
    if (state !== myState) return;
    myState.users.loading = false;
    myState.users.loaded = true;
    if (error) myState.users.error = error;
    else myState.users.list = list;
    if (myState.activeTab === 'users') renderCurrentTab(container);
    updateTabCounts(container);
}

function getFilteredUsers() {
    const list = Array.isArray(state.users.list) ? state.users.list : [];
    const q = String(state.users.search || '').trim().toLowerCase();
    let filtered = list.filter(u => {
        if (!q) return true;
        return [u.user, u.ip, u.os, u.browser, u.region, u.version, u.environment, u.cpu]
            .some(v => String(v ?? '').toLowerCase().includes(q));
    });
    const sort = state.users.sort || 'events';
    filtered = [...filtered].sort((a, b) => {
        if (sort === 'recent') return (parseDate(b.last_seen)?.getTime() || 0) - (parseDate(a.last_seen)?.getTime() || 0);
        if (sort === 'ip') return String(a.ip || '').localeCompare(String(b.ip || ''), undefined, { numeric: true });
        if (sort === 'user') return String(a.user || a.ip || '').localeCompare(String(b.user || b.ip || ''));
        return Number(b.event_count || 0) - Number(a.event_count || 0);
    });
    return filtered;
}

function renderUsersTableInnerHtml() {
    const filtered = getFilteredUsers();
    if (filtered.length === 0) {
        return `<div class="issue-empty-block">${state.users.list.length === 0 ? 'No affected users recorded.' : 'No users match the current filter.'}</div>`;
    }
    return `
        <div class="issue-table-wrap">
            <table class="issue-table issue-users-table">
                <thead>
                    <tr>
                        <th>User / IP</th>
                        <th>Events</th>
                        <th>Environment</th>
                        <th>Release</th>
                        <th>OS / Browser</th>
                        <th>Region</th>
                        <th>CPU</th>
                        <th>Last Seen</th>
                        <th></th>
                    </tr>
                </thead>
                <tbody>
                    ${filtered.map(u => {
                        const pct = Math.max(0, Math.min(100, Number(u.percentage) || 0));
                        return `
                            <tr>
                                <td>
                                    <div class="issue-user-ident">${esc(u.user || 'Anonymous')}</div>
                                    <div class="issue-mono issue-subtle">${esc(u.ip || 'No IP')}</div>
                                </td>
                                <td>
                                    <div class="issue-user-events"><strong>${esc(u.event_count)}</strong> <span class="issue-subtle">(${esc(pct)}%)</span></div>
                                    <div class="issue-progress"><div class="issue-progress-fill" style="width: ${pct}%;"></div></div>
                                </td>
                                <td>${esc(u.environment || '—')}</td>
                                <td>${esc(u.version || '—')}</td>
                                <td>
                                    <div>${esc(u.os || '—')}</div>
                                    <div class="issue-subtle">${esc(u.browser || '—')}</div>
                                </td>
                                <td>${esc(u.region || '—')}</td>
                                <td class="issue-subtle">${esc(u.cpu || '—')}</td>
                                <td>
                                    <div title="${escapeAttr(u.last_seen || '')}">${esc(fmtDateTime(u.last_seen))}</div>
                                    <div class="issue-subtle">${esc(fmtRelative(u.last_seen))}</div>
                                </td>
                                <td>${u.ip ? `<button class="btn issue-small-btn" data-action="filter-ip" data-ip="${escapeAttr(u.ip)}" title="Show only events from ${escapeAttr(u.ip)}">Filter events</button>` : ''}</td>
                            </tr>
                        `;
                    }).join('')}
                </tbody>
            </table>
        </div>
    `;
}

function renderUsersTabHtml() {
    if (!state.users.loaded && state.users.loading) {
        return loadingHtml('FETCHING_AFFECTED_USERS...');
    }
    if (state.users.error) {
        return emptyHtml(state.users.error);
    }
    if (!state.users.loaded) {
        return loadingHtml('FETCHING_AFFECTED_USERS...');
    }
    const totalEvents = state.users.list.reduce((sum, u) => sum + (Number(u.event_count) || 0), 0);
    const filtered = getFilteredUsers();
    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Affected Users</div>
                        <div class="issue-panel-sub">${state.users.list.length} user source${state.users.list.length === 1 ? '' : 's'} · ${totalEvents} event${totalEvents === 1 ? '' : 's'} · ${filtered.length} shown</div>
                    </div>
                    <div class="issue-stack-controls">
                        <input class="issue-input" type="search" placeholder="Search users, IP, OS, browser, release…" data-users-search value="${escapeAttr(state.users.search || '')}" autocomplete="off">
                        <select class="issue-select" data-users-sort aria-label="Sort users">
                            <option value="events"${state.users.sort === 'events' ? ' selected' : ''}>Most events</option>
                            <option value="recent"${state.users.sort === 'recent' ? ' selected' : ''}>Most recent</option>
                            <option value="ip"${state.users.sort === 'ip' ? ' selected' : ''}>IP address</option>
                            <option value="user"${state.users.sort === 'user' ? ' selected' : ''}>User identity</option>
                        </select>
                    </div>
                </div>
                <div id="users-table-body">${renderUsersTableInnerHtml()}</div>
            </div>
        </div>
    `;
}

function refreshUsersTable(container) {
    const el = container.querySelector('#users-table-body');
    if (el) el.innerHTML = renderUsersTableInnerHtml();
}

// ---------------------------------------------------------------------------
// JSON tab
// ---------------------------------------------------------------------------

function renderJsonTabHtml(data) {
    const text = state.jsonCompact ? JSON.stringify(data) : JSON.stringify(data, null, 2);
    return `
        <div class="issue-tab-body">
            <div class="card issue-card">
                <div class="issue-panel-toolbar">
                    <div>
                        <div class="issue-panel-title">Event JSON</div>
                        <div class="issue-panel-sub">Full raw payload for event <span class="issue-mono">${esc(data.id || '')}</span></div>
                    </div>
                    <div class="issue-stack-controls">
                        <div class="stacktrace-toggle">
                            <button class="toggle-btn ${!state.jsonCompact ? 'active' : ''}" data-action="json-toggle">Pretty</button>
                            <button class="toggle-btn ${state.jsonCompact ? 'active' : ''}" data-action="json-toggle">Compact</button>
                        </div>
                        <button class="btn issue-small-btn" data-action="copy-json">Copy JSON</button>
                    </div>
                </div>
                <pre class="issue-json-pre issue-json-full">${esc(text)}</pre>
            </div>
        </div>
    `;
}

// ---------------------------------------------------------------------------
// Existing header actions / context formatting (preserved)
// ---------------------------------------------------------------------------

window.setStackTraceOrder = (order) => {
    const contentDiv = document.querySelector('#event-detail-content');
    if (contentDiv && state) {
        setStackOrder(contentDiv.closest('.detail-container') || document, order);
    }
};

window.resolveIssueWithVersion = async () => {
    const id = store.currentIssueId;
    const version = document.getElementById('fix-version')?.value;
    if (confirm(`Mark this issue as resolved ${version ? `in version ${version}` : ''}?`)) {
        const issue = (store.stats.issues || []).find(i => i.id === id);
        const projectId = issue ? issue.project_id : (window.activeIssueProjectId || store.currentProjectId || 'all');
        const res = await api(`/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}`, {
            method: 'PUT',
            body: JSON.stringify({ status: 'resolved', resolved_in_version: version })
        });
        if (res.status !== 200) {
            alert(`Failed to resolve issue${res.error ? `: ${res.error}` : ''}`);
            return;
        }
        await refreshData();
        window.navigate('issues');
    }
};

window.suppressIssue = async (stateToSet) => {
    const id = store.currentIssueId;
    if (confirm(`Are you sure you want to ${stateToSet ? 'SUPPRESS' : 'UNSUPPRESS'} this issue? ${stateToSet ? 'New event details will no longer be stored.' : ''}`)) {
        const issue = (store.stats.issues || []).find(i => i.id === id);
        const projectId = issue ? issue.project_id : (window.activeIssueProjectId || store.currentProjectId || 'all');
        const res = await api(`/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}`, {
            method: 'PUT',
            body: JSON.stringify({ is_suppressed: stateToSet })
        });
        if (res.status !== 200) {
            alert(`Failed to update issue${res.error ? `: ${res.error}` : ''}`);
            return;
        }
        await refreshData();
        window.navigate('issue_detail', { issueId: id, projectId: projectId });
    }
};

window.deleteIssuePermanently = async () => {
    const id = store.currentIssueId;
    if (confirm('⚠️ PERMANENT DELETE: This will remove ALL logs and history for this issue. This action cannot be undone. Proceed?')) {
        const issue = (store.stats.issues || []).find(i => i.id === id);
        const projectId = issue ? issue.project_id : (window.activeIssueProjectId || store.currentProjectId || 'all');

        const res = await api(`/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}`, { method: 'DELETE' });
        if (res.status !== 200 && res.status !== 204) {
            alert(`Failed to delete issue${res.error ? `: ${res.error}` : ''}`);
            return;
        }
        // Navigate to issues feed first to prevent re-rendering the deleted detail view during refreshData
        window.navigate('issues');
        await refreshData();
    }
};

window.copyIssueToClipboard = async () => {
    const contentEl = document.getElementById('event-detail-content');
    if (!contentEl) return;
    const content = contentEl.innerText;
    try {
        await navigator.clipboard.writeText(content);
        const btn = document.querySelector('[data-action="copy-issue"]');
        if (!btn) return;
        const oldText = btn.innerText;
        btn.innerText = 'Copied!';
        btn.style.background = '#2ecc71';
        btn.style.color = 'white';
        setTimeout(() => {
            btn.innerText = oldText;
            btn.style.background = '';
            btn.style.color = '';
        }, 2000);
    } catch (err) {
        alert('Failed to copy. Please select text manually.');
    }
};

window.resolveIssue = async () => {
    const id = store.currentIssueId;
    if (confirm('Mark this issue as resolved?')) {
        const issue = (store.stats.issues || []).find(i => i.id === id);
        const projectId = issue ? issue.project_id : (window.activeIssueProjectId || store.currentProjectId || 'all');
        const res = await api(`/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}/resolve`, { method: 'POST' });
        if (res.status !== 200) {
            alert(`Failed to resolve issue${res.error ? `: ${res.error}` : ''}`);
            return;
        }
        await refreshData();
        window.navigate('issues');
    }
};

window.exportIssue = () => {
    const id = store.currentIssueId;
    const format = document.getElementById('export-format')?.value || 'json';
    const issue = (store.stats.issues || []).find(i => i.id === id);
    const projectId = issue ? issue.project_id : (window.activeIssueProjectId || store.currentProjectId || 'all');
    window.location.href = `/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}/export?format=${encodeURIComponent(format)}`;
};

function formatContextKey(key) {
    if (!key) return '';
    const upperKeys = ['cpu', 'gpu', 'ram', 'os', 'ip', 'id', 'sdk', 'url'];
    return String(key)
        .split(/[_\s]+|(?=[A-Z])/)
        .map(word => {
            const low = word.toLowerCase();
            if (upperKeys.includes(low)) return low.toUpperCase();
            return low.charAt(0).toUpperCase() + low.slice(1);
        })
        .join(' ')
        .trim();
}

function formatContextValue(key, val, mask = false) {
    if (val === null || val === undefined || val === 'null') {
        return `<span style="color: #70a1ff; font-family: 'Roboto Mono', monospace; font-size: 11px; font-weight: 800;">null</span>`;
    }

    const lowKey = String(key || '').toLowerCase();
    if (lowKey.includes('size') || lowKey.includes('memory') || lowKey.includes('storage') || lowKey.includes('ram')) {
        const num = Number(val);
        if (!isNaN(num) && num > 0) {
            if (num >= 1024 ** 3) return (num / (1024 ** 3)).toFixed(1) + ' GB';
            if (num >= 1024 ** 2) return (num / (1024 ** 2)).toFixed(1) + ' MB';
            if (num >= 1024) return (num / 1024).toFixed(1) + ' KB';
            return num + ' B';
        }
    }

    if (typeof val === 'object') {
        const shown = mask ? JSON.parse(JSON.stringify(val, (k, v) => {
            if (k && typeof v === 'string' && ['api_key', 'token', 'password', 'secret', 'auth', 'email'].some(s => k.toLowerCase().includes(s))) {
                return maskSensitive(k, v);
            }
            return v;
        })) : val;
        return `<pre style="margin: 0; padding: 10px; background: var(--bg-sub); border: 1px solid var(--border); border-radius: 4px; font-family: monospace; font-size: 11px; white-space: pre-wrap; word-break: break-all; color: var(--text-primary); max-height: 200px; overflow-y: auto;">${escapeHtml(JSON.stringify(shown, null, 2))}</pre>`;
    }

    return escapeHtml(mask ? safeMaskedValue(key, val) : String(val));
}
