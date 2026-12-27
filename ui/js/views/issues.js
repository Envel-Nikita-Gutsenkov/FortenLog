import { store } from '../store.js';
import { formatRelativeTime, escapeHtml, escapeAttr } from '../utils.js';

const DENSITIES = ['comfortable', 'compact', 'ultra'];
const DENSITY_STORAGE_KEY = 'fortenlog_issues_density';

function getDensity() {
    const current = store.filters.issuesDensity;
    if (DENSITIES.includes(current)) return current;
    try {
        const saved = localStorage.getItem(DENSITY_STORAGE_KEY);
        if (DENSITIES.includes(saved)) {
            store.filters.issuesDensity = saved;
            return saved;
        }
    } catch (_) { /* storage unavailable */ }
    store.filters.issuesDensity = 'comfortable';
    return 'comfortable';
}

function saveDensity(density) {
    store.filters.issuesDensity = density;
    try { localStorage.setItem(DENSITY_STORAGE_KEY, density); } catch (_) { /* storage unavailable */ }
}

function statusKey(issue) {
    if (issue.is_suppressed) return 'suppressed';
    if (issue.status === 'resolved') return 'resolved';
    return 'unhandled';
}

export function renderIssueList(container) {
    let issues = [...(store.stats.issues || [])];

    if (store.currentProjectId !== 'all') {
        issues = issues.filter(i => i.project_id === store.currentProjectId);
    }

    const limit = store.filters.issuesLimit || 15;
    if (!store.filters.issuesPage) {
        store.filters.issuesPage = 1;
    }
    const density = getDensity();

    // Filtering
    const search = (store.filters.search || '').toLowerCase();
    const statusFilter = store.filters.status || 'all';

    const filtered = issues.filter(i => {
        const matchesSearch = String(i.title || '').toLowerCase().includes(search) || String(i.culprit || '').toLowerCase().includes(search);
        const matchesStatus = statusFilter === 'all' ||
                             (statusFilter === 'resolved' && i.status === 'resolved') ||
                             (statusFilter === 'unhandled' && i.status !== 'resolved' && !i.is_suppressed) ||
                             (statusFilter === 'suppressed' && i.is_suppressed);
        return matchesSearch && matchesStatus;
    });

    // Sorting
    const { sortKey, sortDir } = store.filters;
    filtered.sort((a, b) => {
        let valA = a[sortKey];
        let valB = b[sortKey];

        if (typeof valA === 'string') {
            valA = valA.toLowerCase();
            valB = (valB || '').toLowerCase();
        }

        if (valA < valB) return sortDir === 'asc' ? -1 : 1;
        if (valA > valB) return sortDir === 'asc' ? 1 : -1;
        return 0;
    });

    const total = filtered.length;
    const totalPages = Math.ceil(total / limit) || 1;
    if (store.filters.issuesPage > totalPages) {
        store.filters.issuesPage = totalPages;
    }
    const currentPage = store.filters.issuesPage;
    const offset = (currentPage - 1) * limit;
    const paginatedList = filtered.slice(offset, offset + limit);

    const rowsHtml = paginatedList.map(i => {
        const project = store.projects.find(p => p.id === i.project_id);
        const key = statusKey(i);
        const status = i.status || 'unhandled';
        return `
            <tr class="issue-row ${i.status === 'resolved' ? 'resolved' : ''} ${i.is_suppressed ? 'suppressed' : ''}" data-id="${escapeHtml(i.id)}">
                <td class="issue-cell-main">
                    <div class="issue-main">
                        <div class="issue-title-row">
                            <span class="issue-status-dot status-${key}" title="${escapeAttr(status)}" aria-hidden="true"></span>
                            <span class="issue-title" title="${escapeAttr(i.title)}">${escapeHtml(i.title)}</span>
                            ${i.is_suppressed ? '<span class="issue-flag issue-flag-suppressed">SUPPRESSED</span>' : ''}
                            ${i.resolved_in_version ? `<span class="issue-flag issue-flag-version">${escapeHtml(i.resolved_in_version)}</span>` : ''}
                            ${store.currentProjectId === 'all' ? `<span class="issue-flag issue-flag-project">${escapeHtml(project ? project.id : i.project_id)}</span>` : ''}
                        </div>
                        <div class="issue-culprit">${escapeHtml(i.culprit || 'unknown source')}</div>
                        <div class="issue-meta">
                            <span class="issue-status-badge status-${key}">${escapeHtml(status)}</span>
                        </div>
                    </div>
                </td>
                <td class="issue-cell-count"><span class="issue-count">${escapeHtml(i.count)}</span></td>
                <td class="issue-cell-users">
                    <span class="issue-users-affected" title="Show affected users">
                        ${escapeHtml(i.users_affected || 1)}
                    </span>
                </td>
                <td class="issue-cell-seen">${escapeHtml(formatRelativeTime(i.last_seen))}</td>
            </tr>
        `;
    }).join('');

    container.innerHTML = `
        <div class="issue-toolbar">
            <div class="issue-count-label">${total} Issues</div>
            <input type="text" class="search-input issue-search" placeholder="Search by title or culprit..." value="${escapeAttr(store.filters.search)}" id="issue-search">

            <div class="tabs-sentry">
                <button class="tab-btn ${statusFilter === 'all' ? 'active' : ''}" data-status="all">All</button>
                <button class="tab-btn ${statusFilter === 'unhandled' ? 'active' : ''}" data-status="unhandled">Unhandled</button>
                <button class="tab-btn ${statusFilter === 'resolved' ? 'active' : ''}" data-status="resolved">Resolved</button>
                <button class="tab-btn ${statusFilter === 'suppressed' ? 'active' : ''}" data-status="suppressed">Suppressed</button>
            </div>

            <div class="density-switch" id="issue-density" role="group" aria-label="Display density">
                <button type="button" class="density-btn ${density === 'comfortable' ? 'active' : ''}" data-density="comfortable" title="Comfortable: full details">Comfortable</button>
                <button type="button" class="density-btn ${density === 'compact' ? 'active' : ''}" data-density="compact" title="Compact: hide extra badges">Compact</button>
                <button type="button" class="density-btn ${density === 'ultra' ? 'active' : ''}" data-density="ultra" title="Ultra compact: single line rows">Ultra</button>
            </div>
        </div>
        <div class="issue-list-container issue-density-${density}" style="padding: 0 16px;">
            <table class="issue-table">
                <thead>
                    <tr>
                        <th class="sortable" data-key="title">ISSUE ${renderSortIcon('title')}</th>
                        <th class="sortable issue-col-count" data-key="count">EVENTS ${renderSortIcon('count')}</th>
                        <th class="sortable issue-col-users" data-key="users_affected">USERS ${renderSortIcon('users_affected')}</th>
                        <th class="sortable issue-col-seen" data-key="last_seen">LAST SEEN ${renderSortIcon('last_seen')}</th>
                    </tr>
                </thead>
                <tbody>
                    ${rowsHtml}
                </tbody>
            </table>
            ${total === 0 ? '<div class="no-data" style="padding: 100px;">NO_ISSUES_FOUND</div>' : ''}

            <div class="issue-pagination">
                <div class="issue-pagination-left">
                    <div id="issue-pagination-info" class="issue-pagination-info">
                        Showing ${total === 0 ? '0-0' : `${offset + 1}-${Math.min(offset + limit, total)}`} of ${total} issues
                    </div>
                    <div class="issue-page-size">
                        <span class="issue-page-size-label">Per Page:</span>
                        <select id="issue-limit-select" class="search-input issue-limit-select">
                            <option value="15" ${limit === 15 ? 'selected' : ''}>15</option>
                            <option value="25" ${limit === 25 ? 'selected' : ''}>25</option>
                            <option value="50" ${limit === 50 ? 'selected' : ''}>50</option>
                            <option value="100" ${limit === 100 ? 'selected' : ''}>100</option>
                        </select>
                    </div>
                </div>
                <div id="issue-pagination-buttons" class="issue-pagination-buttons"></div>
            </div>
        </div>
    `;

    // Render pagination buttons
    const pagButtons = container.querySelector('#issue-pagination-buttons');
    if (pagButtons && total > 0) {
        let btnHtml = '';
        btnHtml += `<button class="btn btn-sm" ${currentPage === 1 ? 'disabled' : ''} data-page="${currentPage - 1}">&laquo; Prev</button>`;

        const maxVisible = 5;
        let startPage = Math.max(1, currentPage - 2);
        let endPage = Math.min(totalPages, startPage + maxVisible - 1);
        if (endPage - startPage < maxVisible - 1) {
            startPage = Math.max(1, endPage - maxVisible + 1);
        }

        if (startPage > 1) {
            btnHtml += `<button class="btn btn-sm" data-page="1">1</button>`;
            if (startPage > 2) btnHtml += '<span class="issue-ellipsis">...</span>';
        }

        for (let p = startPage; p <= endPage; p++) {
            btnHtml += `<button class="btn btn-sm ${currentPage === p ? 'active' : ''}" data-page="${p}">${p}</button>`;
        }

        if (endPage < totalPages) {
            if (endPage < totalPages - 1) btnHtml += '<span class="issue-ellipsis">...</span>';
            btnHtml += `<button class="btn btn-sm" data-page="${totalPages}">${totalPages}</button>`;
        }

        btnHtml += `<button class="btn btn-sm" ${currentPage === totalPages ? 'disabled' : ''} data-page="${currentPage + 1}">Next &raquo;</button>`;
        pagButtons.innerHTML = btnHtml;
    }

    // Events
    container.querySelector('#issue-limit-select')?.addEventListener('change', (e) => {
        store.filters.issuesLimit = parseInt(e.target.value, 10);
        store.filters.issuesPage = 1;
        renderIssueList(container);
    });

    container.querySelector('#issue-search')?.addEventListener('input', (e) => {
        const value = e.target.value;
        const caret = e.target.selectionStart;
        store.filters.search = value;
        store.filters.issuesPage = 1;
        renderIssueList(container);
        // Re-focus the freshly rendered search input while preserving caret position
        const freshInput = container.querySelector('#issue-search');
        if (freshInput) {
            freshInput.focus();
            try { freshInput.setSelectionRange(caret, caret); } catch { /* noop */ }
        }
    });

    container.querySelectorAll('.tab-btn').forEach(btn => {
        btn.onclick = () => {
            store.filters.status = btn.getAttribute('data-status');
            store.filters.issuesPage = 1;
            renderIssueList(container);
        };
    });

    container.querySelectorAll('.density-btn').forEach(btn => {
        btn.onclick = () => {
            const value = btn.getAttribute('data-density');
            if (!DENSITIES.includes(value)) return;
            saveDensity(value);
            renderIssueList(container);
        };
    });

    container.querySelectorAll('.sortable').forEach(th => {
        th.addEventListener('click', () => {
            const key = th.getAttribute('data-key');
            if (store.filters.sortKey === key) {
                store.filters.sortDir = store.filters.sortDir === 'asc' ? 'desc' : 'asc';
            } else {
                store.filters.sortKey = key;
                store.filters.sortDir = 'desc';
            }
            store.filters.issuesPage = 1;
            renderIssueList(container);
        });
    });

    container.querySelector('.issue-list-container')?.addEventListener('click', (e) => {
        const affectedEl = e.target.closest('.issue-users-affected');
        if (affectedEl) {
            e.stopPropagation();
            const row = affectedEl.closest('.issue-row');
            if (row) window.showAffectedUsers(row.getAttribute('data-id'));
            return;
        }
    });

    pagButtons?.addEventListener('click', (e) => {
        const pageBtn = e.target.closest('[data-page]');
        if (pageBtn && !pageBtn.disabled) {
            const page = parseInt(pageBtn.getAttribute('data-page'), 10);
            if (!isNaN(page)) window.changeIssuesPage(page);
        }
    });

    container.querySelectorAll('.issue-row').forEach(row => {
        row.addEventListener('click', (e) => {
            if (e.target.tagName === 'BUTTON' || e.target.closest('button')) return;
            if (e.target.closest('.issue-users-affected')) return;
            const id = row.getAttribute('data-id');
            window.dispatchEvent(new CustomEvent('navigate', { detail: { path: 'issue_detail', issueId: id } }));
        });
    });
}

// Global page change handler
window.changeIssuesPage = (page) => {
    store.filters.issuesPage = page;
    const container = document.getElementById('view-content');
    if (container) {
        renderIssueList(container);
    }
};

function renderSortIcon(key) {
    if (store.filters.sortKey !== key) return '<span class="sort-icon">↕</span>';
    return store.filters.sortDir === 'asc' ? '↑' : '↓';
}
