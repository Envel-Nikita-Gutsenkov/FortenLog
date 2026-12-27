import { escapeHtml, escapeAttr } from '../utils.js';
import { api } from '../api.js';
import { store } from '../store.js';

// Module-level state survives navigating away and back within the same session,
// so chat drafts and pending requests keep running in parallel across chats.
const chatCache = new Map(); // chatId -> { messages, proposals, sending, error, draft, issueId }
const session = {
    status: null,
    chats: [],
    projects: [],
    activeChatId: null,
    historyTtlHours: 24,
    newChatProjectId: '',
    root: null,
};

function getChatState(chatId) {
    if (!chatCache.has(chatId)) {
        chatCache.set(chatId, {
            messages: [],
            proposals: [],
            loaded: false,
            loading: false,
            sending: false,
            cancelling: false,
            sendingStartedAt: 0,
            sendBaseline: null,
            pollTimer: null,
            scrollToBottom: false,
            error: '',
            draft: '',
            issueId: '',
        });
    }
    return chatCache.get(chatId);
}

function fmtNumber(n) {
    const value = Number(n) || 0;
    return value.toLocaleString('en-US');
}

function fmtDate(value) {
    if (!value) return '';
    const d = new Date(value);
    if (Number.isNaN(d.getTime())) return String(value);
    return d.toLocaleString();
}

function fmtTime(value) {
    if (!value) return '';
    const d = new Date(value);
    if (Number.isNaN(d.getTime())) return String(value);
    return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

function projectName(id) {
    if (!id) return 'No project';
    const p = session.projects.find(p => p.id === id);
    return p ? p.name : id;
}

function findChat(chatId) {
    return session.chats.find(c => c.id === chatId) || null;
}

function defaultProjectId() {
    const fromStore = store.currentProjectId;
    if (fromStore && fromStore !== 'all' && fromStore !== 'none' && session.projects.some(p => p.id === fromStore)) {
        return fromStore;
    }
    return session.projects.length > 0 ? session.projects[0].id : '';
}

// --- Safe markdown-lite rendering -------------------------------------------

function renderInline(escapedLine) {
    return escapedLine
        .replace(/`([^`]+)`/g, '<code>$1</code>')
        .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
}

function renderMarkdownLite(text) {
    const lines = String(text || '').split('\n');
    const out = [];
    let inCode = false;
    let codeBuf = [];
    for (const line of lines) {
        if (/^```/.test(line.trim())) {
            if (inCode) {
                out.push(`<pre class="ai-code">${escapeHtml(codeBuf.join('\n'))}</pre>`);
                codeBuf = [];
                inCode = false;
            } else {
                inCode = true;
            }
            continue;
        }
        if (inCode) {
            codeBuf.push(line);
            continue;
        }
        const escaped = escapeHtml(line);
        if (/^\s*$/.test(line)) {
            out.push('<div class="ai-md-gap"></div>');
        } else if (/^\s*[-*]\s+/.test(line)) {
            out.push(`<div class="ai-md-li">${renderInline(escaped.replace(/^\s*[-*]\s+/, ''))}</div>`);
        } else if (/^\s*#{1,4}\s+/.test(line)) {
            out.push(`<div class="ai-md-heading">${renderInline(escaped.replace(/^\s*#{1,4}\s+/, ''))}</div>`);
        } else {
            out.push(`<div class="ai-md-line">${renderInline(escaped)}</div>`);
        }
    }
    if (inCode) {
        out.push(`<pre class="ai-code">${escapeHtml(codeBuf.join('\n'))}</pre>`);
    }
    return out.join('');
}

// --- Rendering ---------------------------------------------------------------

function noticeHtml() {
    const status = session.status;
    if (!status) return '';
    if (!status.enabled) {
        const adminLink = status.can_manage
            ? ' <a href="/ai-settings" data-nav="ai_settings" class="ai-inline-link">Open AI Settings</a> to configure a provider and model.'
            : ' Ask an administrator to enable the AI assistant.';
        return `<div class="ai-notice">The AI assistant is currently disabled.${adminLink}</div>`;
    }
    if (!status.configured) {
        const adminLink = status.can_manage
            ? ' <a href="/ai-settings" data-nav="ai_settings" class="ai-inline-link">Open AI Settings</a> to add an API key and model.'
            : ' Ask an administrator to finish configuring the AI assistant.';
        return `<div class="ai-notice">The AI assistant is not fully configured.${adminLink}</div>`;
    }
    return '';
}

function budgetHtml() {
    const budget = session.status && session.status.budget;
    if (!budget) return '';
    if (budget.unlimited) {
        return `<span class="ai-budget-text">${fmtNumber(budget.used)} tokens this month (no monthly limit)</span>`;
    }
    const pct = Math.max(0, Math.min(100, Number(budget.used_percent) || 0));
    const warn = pct >= 90 ? ' ai-budget-warn' : (pct >= 75 ? ' ai-budget-mid' : '');
    return `
        <div class="ai-budget">
            <div class="ai-budget-bar"><div class="ai-budget-fill${warn}" style="width: ${pct}%;"></div></div>
            <span class="ai-budget-text">${fmtNumber(budget.used)} / ${fmtNumber(budget.limit)} tokens this month (${escapeHtml(String(budget.used_percent))}%)</span>
        </div>`;
}

function chatsListHtml() {
    if (session.chats.length === 0) {
        return `<div class="ai-empty-small">No chats yet. Pick a project and start a new chat.</div>`;
    }
    return session.chats.map(chat => {
        const active = chat.id === session.activeChatId ? ' active' : '';
        const st = chatCache.get(chat.id);
        const busy = st && st.sending ? ' <span class="ai-busy-dot" title="Responding…"></span>' : '';
        const preview = chat.last_preview ? `<div class="ai-chat-preview">${escapeHtml(chat.last_preview)}</div>` : '';
        return `
            <div class="ai-chat-item${active}" data-ai-action="select-chat" data-chat-id="${escapeAttr(chat.id)}" role="button" tabindex="0">
                <div class="ai-chat-item-main">
                    <div class="ai-chat-title">${escapeHtml(chat.title || 'New chat')}${busy}</div>
                    <div class="ai-chat-meta">${escapeHtml(projectName(chat.project_id))} · ${escapeHtml(fmtTime(chat.updated_at))}</div>
                    ${preview}
                </div>
                <div class="ai-chat-item-actions">
                    <button type="button" class="btn btn-sm" data-ai-action="clear-chat" data-chat-id="${escapeAttr(chat.id)}" title="Clear messages">Clear</button>
                    <button type="button" class="btn btn-sm btn-danger" data-ai-action="delete-chat" data-chat-id="${escapeAttr(chat.id)}" title="Delete chat">&times;</button>
                </div>
            </div>`;
    }).join('');
}

function proposalWidgetsHtml(proposal) {
    const source = proposal.after || proposal.before;
    const widgets = source && Array.isArray(source.config) ? source.config : [];
    if (widgets.length === 0) return '';
    return `<div class="ai-proposal-widgets">${widgets.map(w => {
        const metric = (w && w.metric) || {};
        const query = (metric && metric.query) || {};
        const chart = metric.chart || '';
        const queryType = query.type || '';
        const palette = (w && w.colorPalette) || '';
        const span = w && w.widthSpan ? `span ${w.widthSpan}/4` : '';
        return `<span class="ai-widget-chip" title="${escapeAttr(widgetsTitle(w))}">
            <strong>${escapeHtml((w && w.title) || 'Widget')}</strong>
            ${chart ? `<span>${escapeHtml(chart)}</span>` : ''}
            ${queryType ? `<span>${escapeHtml(queryType)}</span>` : ''}
            ${palette ? `<span>${escapeHtml(palette)}</span>` : ''}
            ${span ? `<span>${escapeHtml(span)}</span>` : ''}
        </span>`;
    }).join('')}</div>`;
}

function widgetsTitle(w) {
    if (!w) return '';
    const metric = w.metric || {};
    return `${w.title || 'Widget'} (${metric.chart || 'chart'}, ${(metric.query && metric.query.type) || 'query'})`;
}

function proposalCardHtml(p) {
    const status = p.status || 'pending';
    const badgeClass = `ai-badge ai-badge-${escapeAttr(status)}`;
    const detailSource = status === 'pending' ? (p.after || p.before) : (p.after || p.before);
    let detailJson = '';
    try {
        detailJson = JSON.stringify(detailSource || {}, null, 2);
    } catch (_) {
        detailJson = '';
    }
    if (detailJson.length > 6000) detailJson = detailJson.slice(0, 6000) + '\n… (truncated)';

    let actions = '';
    if (status === 'pending') {
        actions = `
            <button type="button" class="btn btn-primary btn-sm" data-ai-action="proposal-accept" data-proposal-id="${escapeAttr(p.id)}">Accept</button>
            <button type="button" class="btn btn-ghost btn-sm" data-ai-action="proposal-reject" data-proposal-id="${escapeAttr(p.id)}">Reject</button>`;
    } else if (status === 'accepted' && p.rollback_available) {
        actions = `<button type="button" class="btn btn-danger btn-sm" data-ai-action="proposal-revert" data-proposal-id="${escapeAttr(p.id)}">Revert</button>`;
    }

    let note = '';
    if (status === 'accepted') {
        if (p.rollback_available && p.expires_at) {
            note = `<span class="ai-proposal-note">Revert available until ${escapeHtml(fmtDate(p.expires_at))}</span>`;
        } else if (p.expires_at) {
            note = `<span class="ai-proposal-note">Rollback window expired (${escapeHtml(fmtDate(p.expires_at))})</span>`;
        }
    }

    return `
        <div class="ai-proposal-card" data-proposal-id="${escapeAttr(p.id)}">
            <div class="ai-proposal-head">
                <div>
                    <div class="ai-proposal-title">${escapeHtml(p.dashboard_name || 'Dashboard')}</div>
                    <div class="ai-proposal-summary">${escapeHtml(p.change_summary || '')}</div>
                </div>
                <span class="${badgeClass}">${escapeHtml(status)}</span>
            </div>
            <div class="ai-proposal-meta">
                ${p.project_id ? `<span>Project: ${escapeHtml(projectName(p.project_id))}</span>` : ''}
                <span>Kind: ${escapeHtml(p.kind || 'dashboard')}</span>
                <span>${escapeHtml(fmtDate(p.created_at))}</span>
            </div>
            ${proposalWidgetsHtml(p)}
            <div class="ai-proposal-actions">${actions}${note}</div>
            ${detailJson ? `<details class="ai-proposal-details"><summary>View dashboard JSON</summary><pre class="ai-code">${escapeHtml(detailJson)}</pre></details>` : ''}
        </div>`;
}

const TOOL_LABELS = {
    list_projects: 'Listing accessible projects',
    project_overview: 'Reading project overview',
    list_issues: 'Searching issues',
    get_issue: 'Inspecting issue details',
    list_dashboards: 'Listing dashboards',
    get_dashboard: 'Reading dashboard',
    run_metric: 'Running metric query',
    propose_dashboards: 'Preparing dashboard proposal',
    github_tree: 'Exploring repository tree',
    github_read_file: 'Reading source file',
    github_search: 'Searching repository code',
    list_docs: 'Reading documentation index',
    read_docs: 'Reading FortenLog documentation',
    search_docs: 'Searching FortenLog documentation',
};

function toolLabel(name) {
    if (!name) return 'Running tool';
    return TOOL_LABELS[name] || name.replace(/_/g, ' ');
}

function formatToolArgs(args) {
    if (!args || typeof args !== 'object') return '';
    const entries = Object.entries(args).filter(([, v]) => v !== undefined && v !== null && v !== '');
    if (entries.length === 0) return '';
    const compact = entries.map(([k, v]) => {
        let val;
        if (typeof v === 'string') val = v;
        else {
            try { val = JSON.stringify(v); } catch (_) { val = String(v); }
        }
        if (val.length > 90) val = val.slice(0, 90) + '…';
        return `${k}: ${val}`;
    }).join(' · ');
    return compact.length > 220 ? compact.slice(0, 220) + '…' : compact;
}

function stepStatusOfContent(content) {
    const raw = String(content || '').trim();
    if (!raw) return 'done';
    try {
        const parsed = JSON.parse(raw);
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) && parsed.error) return 'error';
    } catch (_) {
        if (/^error[:\s]/i.test(raw)) return 'error';
    }
    return 'done';
}

function stepIcon(status) {
    if (status === 'done') return '✓';
    if (status === 'error') return '!';
    return '…';
}

function stepsGroupHtml(steps, open) {
    if (!steps || steps.length === 0) return '';
    const label = steps.length === 1 ? '1 step' : `${steps.length} steps`;
    const rows = steps.map(s => {
        const status = s.status || 'done';
        const argsText = formatToolArgs(s.args || s.arguments);
        return `<div class="ai-agent-step ai-agent-step-${escapeAttr(status)}">
            <span class="ai-agent-step-icon">${stepIcon(status)}</span>
            <div class="ai-agent-step-main">
                <div class="ai-agent-step-name">${escapeHtml(toolLabel(s.name))}</div>
                ${argsText ? `<div class="ai-agent-step-args">${escapeHtml(argsText)}</div>` : ''}
            </div>
        </div>`;
    }).join('');
    return `<div class="ai-agent-steps-wrap">
        <details class="ai-agent-steps"${open ? ' open' : ''}>
            <summary><span class="ai-agent-steps-dot"></span>Agent activity <span class="ai-agent-steps-count">${label}</span></summary>
            <div class="ai-agent-steps-list">${rows}</div>
        </details>
    </div>`;
}

function buildTimeline(messages) {
    const timeline = [];
    let stepGroup = null;
    const pending = new Map();
    const flushPending = () => {
        if (pending.size === 0) return;
        if (!stepGroup) { stepGroup = { type: 'steps', steps: [] }; timeline.push(stepGroup); }
        for (const [, call] of pending) {
            stepGroup.steps.push({ name: call.name, args: call.arguments, status: 'pending' });
        }
        pending.clear();
    };

    for (const m of messages || []) {
        if (m.role === 'assistant' && Array.isArray(m.tool_calls) && m.tool_calls.length > 0) {
            if (String(m.content || '').trim()) {
                flushPending();
                stepGroup = null;
                timeline.push({ type: 'assistant', m });
            } else {
                stepGroup = null;
            }
            for (const call of m.tool_calls) {
                const id = call.id || `${m.id || 'call'}-${pending.size}`;
                pending.set(id, { name: call.name, arguments: call.arguments });
            }
            continue;
        }
        if (m.role === 'tool') {
            const call = pending.get(m.tool_call_id);
            if (call) pending.delete(m.tool_call_id);
            if (!stepGroup) {
                stepGroup = { type: 'steps', steps: [] };
                timeline.push(stepGroup);
            }
            stepGroup.steps.push({
                name: m.name || (call && call.name) || 'tool',
                args: call && call.arguments,
                status: stepStatusOfContent(m.content),
            });
            continue;
        }
        if (m.role === 'user') {
            flushPending();
            stepGroup = null;
            timeline.push({ type: 'user', m });
        } else if (m.role === 'assistant') {
            flushPending();
            stepGroup = null;
            if (String(m.content || '').trim()) timeline.push({ type: 'assistant', m });
        }
    }
    flushPending();
    return timeline;
}

function messagesHtml(chatId) {
    const st = getChatState(chatId);
    const chat = findChat(chatId);
    const rows = [];
    const timeline = buildTimeline(st.messages || []);
    const visible = timeline.filter(item => item.type === 'user' || item.type === 'assistant' || item.type === 'steps');

    if (visible.length === 0 && !st.loading && !st.sending) {
        rows.push(`
            <div class="ai-welcome">
                <div class="ai-welcome-title">AI Assistant</div>
                <div class="ai-welcome-text">Ask about issues and events in <strong>${escapeHtml(chat ? projectName(chat.project_id) : 'this project')}</strong>, how to use FortenLog, or ask me to work through a task and create or edit custom dashboards. I can inspect issues, run metric queries, check linked GitHub code and prepare dashboard changes step by step. Dashboard changes are proposed first — you Accept or Reject them, and accepted changes can be reverted for a limited time.</div>
            </div>`);
    }

    for (const item of visible) {
        if (item.type === 'steps') {
            rows.push(stepsGroupHtml(item.steps, Boolean(st.sending)));
        } else if (item.type === 'user') {
            const m = item.m;
            rows.push(`<div class="ai-msg ai-msg-user${m.pending ? ' ai-msg-pending' : ''}"><div class="ai-bubble">${escapeHtml(m.content)}</div><div class="ai-msg-time">${m.pending ? 'Sending…' : escapeHtml(fmtTime(m.created_at))}</div></div>`);
        } else {
            const m = item.m;
            const meta = [];
            if (m.tokens_in || m.tokens_out) {
                meta.push(`${fmtNumber(m.tokens_in)} in / ${fmtNumber(m.tokens_out)} out`);
            }
            if (m.cached_tokens) meta.push(`${fmtNumber(m.cached_tokens)} cached`);
            rows.push(`
                <div class="ai-msg ai-msg-assistant">
                    <div class="ai-bubble ai-md">${renderMarkdownLite(m.content)}</div>
                    <div class="ai-msg-meta">${escapeHtml(fmtTime(m.created_at))}${meta.length ? ' · ' + escapeHtml(meta.join(' · ')) : ''}</div>
                </div>`);
        }
    }

    if (st.loading) {
        rows.push(`<div class="ai-thinking"><div class="spinner spinner-sm"></div> Loading chat…</div>`);
    }
    if (st.sending) {
        const elapsed = st.sendingStartedAt ? Math.max(0, Math.round((Date.now() - st.sendingStartedAt) / 1000)) : 0;
        const statusText = st.cancelling ? 'Stopping…' : `Agent is working through the steps${elapsed ? ` · ${elapsed}s` : ''}…`;
        rows.push(`<div class="ai-thinking ai-thinking-live"><div class="spinner spinner-sm"></div> <span>${escapeHtml(statusText)}</span></div>`);
    }
    if (st.error) {
        rows.push(`<div class="ai-error">${escapeHtml(st.error)}</div>`);
    }

    const proposals = st.proposals || [];
    if (proposals.length > 0) {
        rows.push(`<div class="ai-proposals-section">
            <div class="ai-section-label">Dashboard changes</div>
            ${proposals.map(proposalCardHtml).join('')}
        </div>`);
    }

    return rows.join('');
}

function updateSuggestionsVisibility(chatId) {
    const root = session.root;
    if (!root) return;
    const suggestions = root.querySelector('#ai-suggestions');
    if (!suggestions) return;
    const st = chatId ? getChatState(chatId) : null;
    const hasMessages = Boolean(st && (st.messages || []).some(m =>
        m.role === 'user' || (m.role === 'assistant' && String(m.content || '').trim())
    ));
    suggestions.style.display = hasMessages && !st?.sending ? 'none' : '';
}

function renderChatPane() {
    const root = session.root;
    if (!root) return;
    const messagesEl = root.querySelector('#ai-messages');
    const chatId = session.activeChatId;
    const st = chatId ? getChatState(chatId) : null;
    if (messagesEl) {
        const nearBottom = messagesEl.scrollHeight - messagesEl.scrollTop - messagesEl.clientHeight < 120;
        const prevTop = messagesEl.scrollTop;
        const forceBottom = Boolean(st && st.scrollToBottom);
        messagesEl.innerHTML = chatId ? messagesHtml(chatId) : '';
        if (st) st.scrollToBottom = false;
        if (forceBottom || nearBottom) {
            messagesEl.scrollTop = messagesEl.scrollHeight;
        } else {
            messagesEl.scrollTop = prevTop;
        }
    }
    updateSuggestionsVisibility(chatId);
    updateComposerState();
}

function updateComposerState() {
    const root = session.root;
    if (!root) return;
    const chatId = session.activeChatId;
    const st = chatId ? getChatState(chatId) : null;
    const input = root.querySelector('#ai-input');
    const btn = root.querySelector('#ai-send-btn');
    const stopBtn = root.querySelector('#ai-stop-btn');
    const issueInput = root.querySelector('#ai-issue-input');
    const chat = chatId ? findChat(chatId) : null;
    if (input && document.activeElement !== input) {
        input.value = st ? (st.draft || '') : '';
        autoResizeTextarea(input);
    }
    if (issueInput && document.activeElement !== issueInput) {
        issueInput.value = st ? (st.issueId || '') : '';
    }
    const ready = Boolean(session.status && session.status.enabled && session.status.configured);
    const canSend = ready && Boolean(chat);
    if (input) {
        input.disabled = !canSend;
        input.placeholder = !ready
            ? 'Configure the AI assistant in AI Settings to start chatting…'
            : (chat ? 'Ask a question, analyze issues, or build a dashboard…' : 'Create a new chat first…');
    }
    if (btn) {
        btn.disabled = !canSend || Boolean(st && st.sending);
        btn.textContent = st && st.sending ? 'Working…' : 'Send';
    }
    if (stopBtn) {
        const sending = Boolean(st && st.sending);
        const stopping = Boolean(st && st.cancelling);
        stopBtn.style.display = sending ? '' : 'none';
        stopBtn.disabled = !sending || stopping;
        stopBtn.textContent = stopping ? 'Stopping…' : 'Stop';
    }
    const headActions = root.querySelector('#ai-chat-head-actions');
    if (headActions) headActions.style.display = chat ? '' : 'none';
}

function autoResizeTextarea(el) {
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight || 48, 200)}px`;
}

function renderAll() {
    const root = session.root;
    if (!root) return;
    const list = root.querySelector('#ai-chats-list');
    if (list) list.innerHTML = chatsListHtml();
    const notice = root.querySelector('#ai-notice-slot');
    if (notice) notice.innerHTML = noticeHtml();
    const budget = root.querySelector('#ai-budget-slot');
    if (budget) budget.innerHTML = budgetHtml();
    const titleEl = root.querySelector('#ai-chat-title');
    const metaEl = root.querySelector('#ai-chat-meta');
    const chat = session.activeChatId ? findChat(session.activeChatId) : null;
    if (titleEl) titleEl.textContent = chat ? (chat.title || 'New chat') : 'AI Assistant';
    if (metaEl) {
        metaEl.textContent = chat
            ? `${projectName(chat.project_id)} · history kept for ${session.historyTtlHours}h`
            : `Every chat targets one concrete project · history kept for ${session.historyTtlHours}h`;
    }
    const issueWrap = root.querySelector('#ai-issue-wrap');
    if (issueWrap) issueWrap.style.display = chat ? '' : 'none';
    const emptyPane = root.querySelector('#ai-chat-empty');
    const chatPane = root.querySelector('#ai-chat-pane');
    if (emptyPane) emptyPane.style.display = chat ? 'none' : 'flex';
    if (chatPane) chatPane.style.display = chat ? 'flex' : 'none';
    renderChatPane();
}

function chatShellHtml() {
    const projects = session.projects || [];
    const projectOptions = projects.map(p =>
        `<option value="${escapeAttr(p.id)}">${escapeHtml(p.name)}</option>`).join('');
    const canCreate = projects.length > 0 && Boolean(session.status && session.status.enabled && session.status.configured);
    return `
    <div class="ai-shell">
        <div class="ai-layout" id="ai-root">
            <aside class="ai-chats-panel">
                <div class="ai-panel-head">
                    <div>
                        <div class="ai-panel-title">AI Assistant</div>
                        <div class="ai-panel-sub">Per-project chat · step-by-step agent</div>
                    </div>
                    <button type="button" class="btn btn-primary btn-sm" id="ai-new-chat-btn">New chat</button>
                </div>
                <div class="ai-new-chat">
                    <select id="ai-new-project" class="form-select" ${canCreate ? '' : 'disabled'}>
                        ${projectOptions}
                    </select>
                    <span class="ai-hint">New chats are bound to the selected project.</span>
                </div>
                <div class="ai-chats-list" id="ai-chats-list"></div>
            </aside>
            <section class="ai-chat-panel">
                <div class="ai-chat-head">
                    <div class="ai-chat-head-main">
                        <div class="ai-chat-title-lg" id="ai-chat-title">AI Assistant</div>
                        <div class="ai-chat-meta" id="ai-chat-meta"></div>
                    </div>
                    <div class="ai-chat-head-side">
                        <div class="ai-chat-head-actions" id="ai-chat-head-actions">
                            <button type="button" class="btn btn-sm" data-ai-action="clear-chat" title="Clear messages">Clear</button>
                            <button type="button" class="btn btn-sm btn-danger" data-ai-action="delete-chat" title="Delete chat">Delete</button>
                        </div>
                        <div id="ai-budget-slot"></div>
                    </div>
                </div>
                <div id="ai-notice-slot"></div>
                <div class="ai-chat-body">
                    <div id="ai-chat-empty" class="ai-chat-empty">
                        <div class="ai-welcome-title">Start or select a chat</div>
                        <div class="ai-welcome-text">Create a new chat for a project on the left. You can keep several chats running in parallel. Context includes the page you are on and an optional issue ID from any view.</div>
                    </div>
                    <div id="ai-chat-pane" style="display:none;">
                        <div class="ai-messages" id="ai-messages"></div>
                        <form class="ai-composer" id="ai-composer">
                            <div class="ai-context-row">
                                <span class="ai-context-page" id="ai-page-context"></span>
                                <span id="ai-issue-wrap" class="ai-issue-wrap">
                                    <label class="ai-issue-label" for="ai-issue-input">Issue ID</label>
                                    <input type="text" id="ai-issue-input" class="form-input ai-issue-input" placeholder="optional" autocomplete="off">
                                </span>
                            </div>
                            <div class="ai-suggestions" id="ai-suggestions">
                                <button type="button" class="ai-suggestion" data-ai-action="suggestion" data-text="Summarize the open issues in this project and point out the most important ones.">Summarize open issues</button>
                                <button type="button" class="ai-suggestion" data-ai-action="suggestion" data-text="Create a dashboard with issue trend, severity breakdown and release adoption charts.">Build a dashboard</button>
                                <button type="button" class="ai-suggestion" data-ai-action="suggestion" data-text="Analyze recent events and suggest useful KPIs for this project.">Analyze events</button>
                                <button type="button" class="ai-suggestion" data-ai-action="suggestion" data-text="How do I create a custom dashboard in FortenLog?">How to use the UI</button>
                            </div>
                            <div class="ai-input-row">
                                <textarea id="ai-input" class="form-input ai-textarea" rows="2" placeholder="Ask a question…"></textarea>
                                <button type="button" class="btn btn-danger" id="ai-stop-btn" data-ai-action="stop" style="display:none;">Stop</button>
                                <button type="submit" class="btn btn-primary" id="ai-send-btn">Send</button>
                            </div>
                            <div class="ai-composer-hint">Enter to send · Shift+Enter for a new line</div>
                        </form>
                    </div>
                </div>
            </section>
        </div>
    </div>`;
}

// --- Data loading ------------------------------------------------------------

async function refreshChats() {
    const res = await api('/api/ai/chats');
    if (res.status === 200 && res.data && Array.isArray(res.data.chats)) {
        session.chats = res.data.chats;
        session.historyTtlHours = res.data.history_ttl_hours;
    }
}

function applyChatPayload(chatId, st, data) {
    if (Array.isArray(data.messages)) {
        const pending = (st.messages || []).filter(m => m.pending);
        let messages = data.messages.slice();
        // While a send is in flight the server may not have persisted the user row yet;
        // keep showing the optimistic bubble until a new user message appears (or the send ends).
        if (pending.length > 0 && st.sending) {
            const baseline = st.sendBaseline;
            const persisted = baseline
                ? messages.some(m => m.role === 'user' && !baseline.has(m.id))
                : false;
            if (!persisted) messages = messages.concat(pending);
        }
        st.messages = messages;
    }
    if (Array.isArray(data.proposals)) st.proposals = data.proposals;
    st.loaded = true;
    if (data.chat) {
        const chat = findChat(chatId);
        if (chat) {
            chat.title = data.chat.title;
            chat.project_id = data.chat.project_id;
        }
    }
}

async function fetchChatIntoState(chatId) {
    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}`);
    if (res.status !== 200 || !res.data) {
        return { ok: false, res };
    }
    const st = getChatState(chatId);
    applyChatPayload(chatId, st, res.data);
    return { ok: true, res };
}

async function loadChat(chatId) {
    const st = getChatState(chatId);
    if (st.loading) return;
    st.loading = true;
    st.error = '';
    renderChatPane();
    const { ok, res } = await fetchChatIntoState(chatId);
    st.loading = false;
    if (ok) {
        st.scrollToBottom = true;
    } else {
        st.error = res.error || 'Failed to load chat';
    }
    if (session.activeChatId === chatId) renderChatPane();
}

function startChatPolling(chatId) {
    const st = getChatState(chatId);
    if (st.pollTimer) clearInterval(st.pollTimer);
    let inFlight = false;
    const tick = async () => {
        if (!st.sending || inFlight) return;
        inFlight = true;
        try {
            const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}`);
            if (!st.sending) return;
            if (res.status === 200 && res.data) {
                applyChatPayload(chatId, st, res.data);
                if (session.activeChatId === chatId) {
                    renderChatPane();
                    const list = session.root && session.root.querySelector('#ai-chats-list');
                    if (list) list.innerHTML = chatsListHtml();
                }
            }
        } catch (_) {
            // Polling is best-effort; the request itself still completes normally.
        } finally {
            inFlight = false;
        }
    };
    tick();
    st.pollTimer = setInterval(tick, 900);
}

function stopChatPolling(chatId) {
    const st = getChatState(chatId);
    if (st && st.pollTimer) {
        clearInterval(st.pollTimer);
        st.pollTimer = null;
    }
}

async function selectChat(chatId) {
    const prevInput = session.root && session.root.querySelector('#ai-input');
    if (prevInput) prevInput.blur();
    session.activeChatId = chatId;
    const st = getChatState(chatId);
    st.scrollToBottom = true;
    renderAll();
    if (!st.loaded) await loadChat(chatId);
    const input = session.root.querySelector('#ai-input');
    if (input) {
        input.focus();
        autoResizeTextarea(input);
    }
}

async function createChat() {
    const root = session.root;
    const select = root.querySelector('#ai-new-project');
    const projectId = (select && select.value) || defaultProjectId();
    if (!projectId) {
        alert('Select a project before creating an AI chat.');
        return;
    }
    const res = await api('/api/ai/chats', {
        method: 'POST',
        body: JSON.stringify({ project_id: projectId }),
    });
    if (res.status !== 200 || !res.data) {
        alert(`Failed to create chat: ${res.error || res.status}`);
        return;
    }
    const chat = res.data;
    session.chats.unshift({
        id: chat.id,
        title: chat.title,
        project_id: chat.project_id,
        created_at: chat.created_at,
        updated_at: chat.updated_at,
        message_count: 0,
        last_preview: null,
    });
    const st = getChatState(chat.id);
    st.scrollToBottom = true;
    const prevInput = root.querySelector('#ai-input');
    if (prevInput) prevInput.blur();
    session.activeChatId = chat.id;
    renderAll();
    const input = root.querySelector('#ai-input');
    if (input) input.focus();
}

async function clearChat(chatId) {
    if (!confirm('Clear all messages in this chat?')) return;
    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}/clear`, { method: 'POST', body: '{}' });
    if (res.status !== 200) {
        alert(`Failed to clear chat: ${res.error || res.status}`);
        return;
    }
    stopChatPolling(chatId);
    const st = getChatState(chatId);
    st.sending = false;
    st.cancelling = false;
    st.sendingStartedAt = 0;
    st.messages = [];
    st.proposals = [];
    st.error = '';
    const chat = findChat(chatId);
    if (chat) {
        chat.message_count = 0;
        chat.last_preview = null;
    }
    renderAll();
}

async function deleteChat(chatId) {
    if (!confirm('Delete this chat and its history?')) return;
    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}`, { method: 'DELETE' });
    if (res.status !== 200) {
        alert(`Failed to delete chat: ${res.error || res.status}`);
        return;
    }
    stopChatPolling(chatId);
    chatCache.delete(chatId);
    session.chats = session.chats.filter(c => c.id !== chatId);
    if (session.activeChatId === chatId) {
        session.activeChatId = session.chats.length ? session.chats[0].id : null;
        if (session.activeChatId && !getChatState(session.activeChatId).loaded) {
            loadChat(session.activeChatId);
        }
    }
    renderAll();
}

async function sendMessage() {
    const chatId = session.activeChatId;
    if (!chatId) return;
    const st = getChatState(chatId);
    const chat = findChat(chatId);
    if (!chat || st.sending) return;
    const root = session.root;
    const input = root.querySelector('#ai-input');
    const issueInput = root.querySelector('#ai-issue-input');
    const content = (input ? input.value : st.draft || '').trim();
    if (!content) return;
    const issueId = issueInput ? issueInput.value.trim() : (st.issueId || '');
    const page = window.location.pathname;

    const optimisticId = `local-user-${Date.now()}`;
    st.error = '';
    st.sending = true;
    st.cancelling = false;
    st.sendingStartedAt = Date.now();
    st.sendBaseline = new Set((st.messages || []).filter(m => !m.pending).map(m => m.id));
    st.draft = '';
    st.scrollToBottom = true;
    st.messages = (st.messages || []).concat([{
        id: optimisticId,
        role: 'user',
        content,
        created_at: new Date().toISOString(),
        pending: true,
    }]);
    if (input) {
        input.value = '';
        autoResizeTextarea(input);
    }
    renderAll();
    startChatPolling(chatId);

    let res;
    try {
        res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}/messages`, {
            method: 'POST',
            body: JSON.stringify({
                content,
                project_id: chat.project_id || undefined,
                page,
                issue_id: issueId || undefined,
            }),
        });
    } catch (err) {
        res = { status: 0, error: (err && err.message) || 'Network error' };
    }

    stopChatPolling(chatId);
    st.sending = false;
    st.cancelling = false;
    st.sendingStartedAt = 0;
    st.sendBaseline = null;
    if (res.status === 200 && res.data) {
        const payload = res.data;
        if (payload.cancelled) {
            // The server stopped the generation and persisted a short assistant note.
            st.error = '';
        }
        if (payload.budget && session.status) {
            session.status.budget = payload.budget;
        }
        const refreshed = await fetchChatIntoState(chatId);
        if (!refreshed.ok) {
            // Fallback if the reload failed: replace optimistic user message with final assistant reply.
            st.messages = (st.messages || []).filter(m => m.id !== optimisticId).concat([{
                id: `local-user-${Date.now()}`,
                role: 'user',
                content,
                created_at: new Date().toISOString(),
            }]);
            if (payload.message) st.messages.push(payload.message);
            if (Array.isArray(payload.proposals) && payload.proposals.length > 0) {
                const existing = new Map((st.proposals || []).map(p => [p.id, p]));
                for (const p of payload.proposals) existing.set(p.id, p);
                st.proposals = Array.from(existing.values());
            }
        }
        await refreshChats();
        st.scrollToBottom = true;
    } else {
        // Failed requests are not persisted; drop the optimistic bubble and restore the draft.
        st.messages = (st.messages || []).filter(m => m.id !== optimisticId);
        st.error = res.error || `Request failed (${res.status})`;
        st.draft = content;
    }
    renderAll();
    if (session.activeChatId === chatId) {
        const inputEl = session.root.querySelector('#ai-input');
        if (inputEl) {
            if (st.draft) inputEl.value = st.draft;
            autoResizeTextarea(inputEl);
            inputEl.focus();
        }
    }
}

async function stopGeneration(chatId) {
    const st = getChatState(chatId);
    if (!chatId || !st.sending || st.cancelling) return;
    st.cancelling = true;
    renderChatPane();
    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}/stop`, { method: 'POST', body: '{}' });
    if (res.status !== 200 && st.sending) {
        st.cancelling = false;
        st.error = res.error || `Failed to stop (${res.status})`;
        if (session.activeChatId === chatId) renderChatPane();
    }
}

async function proposalAction(action, proposalId) {
    const verb = action === 'proposal-accept' ? 'accept' : (action === 'proposal-reject' ? 'reject' : 'revert');
    const res = await api(`/api/ai/proposals/${encodeURIComponent(proposalId)}/${verb}`, { method: 'POST', body: '{}' });
    const st = session.activeChatId ? getChatState(session.activeChatId) : null;
    if (res.status === 200 && res.data) {
        if (st) {
            st.proposals = (st.proposals || []).map(p => p.id === proposalId ? res.data : p);
        }
        const label = verb === 'accept' ? 'accepted' : (verb === 'reject' ? 'rejected' : 'reverted');
        alert(`Dashboard change ${label}.`);
    } else {
        const errText = res.error || `Failed to ${verb} proposal (${res.status})`;
        if (res.data && res.data.proposal && st) {
            st.proposals = st.proposals.map(p => p.id === proposalId ? res.data.proposal : p);
        }
        if (st && res.status === 409) {
            // Refresh proposals to pick up expired/superseded state.
            const chatId = session.activeChatId;
            if (chatId) {
                const reload = await api(`/api/ai/chats/${encodeURIComponent(chatId)}`);
                if (reload.status === 200 && reload.data && Array.isArray(reload.data.proposals)) {
                    st.proposals = reload.data.proposals;
                }
            }
        }
        alert(errText);
    }
    if (session.activeChatId) renderChatPane();
}

// --- Wiring ------------------------------------------------------------------

function wireEvents(root) {
    root.addEventListener('click', (e) => {
        const target = e.target.closest('[data-ai-action]');
        if (!target) return;
        const action = target.dataset.aiAction;
        if (action === 'select-chat') {
            const chatId = target.dataset.chatId;
            if (chatId && chatId !== session.activeChatId) selectChat(chatId);
        } else if (action === 'clear-chat') {
            e.stopPropagation();
            const chatId = target.dataset.chatId || session.activeChatId;
            if (chatId) clearChat(chatId);
        } else if (action === 'delete-chat') {
            e.stopPropagation();
            const chatId = target.dataset.chatId || session.activeChatId;
            if (chatId) deleteChat(chatId);
        } else if (action === 'stop') {
            e.preventDefault();
            const chatId = target.dataset.chatId || session.activeChatId;
            if (chatId) stopGeneration(chatId);
        } else if (action === 'suggestion') {
            const input = root.querySelector('#ai-input');
            if (input && !input.disabled) {
                input.value = target.dataset.text || '';
                autoResizeTextarea(input);
                input.focus();
                const chatId = session.activeChatId;
                if (chatId) getChatState(chatId).draft = input.value;
            }
        } else if (action === 'proposal-accept' || action === 'proposal-reject' || action === 'proposal-revert') {
            const proposalId = target.dataset.proposalId;
            if (proposalId) proposalAction(action, proposalId);
        }
    });

    root.addEventListener('click', (e) => {
        const nav = e.target.closest('[data-nav]');
        if (nav && typeof window.navigate === 'function') {
            e.preventDefault();
            window.navigate(nav.dataset.nav);
        }
    });

    const newBtn = root.querySelector('#ai-new-chat-btn');
    if (newBtn) newBtn.addEventListener('click', () => createChat());

    const projectSelect = root.querySelector('#ai-new-project');
    if (projectSelect) {
        projectSelect.value = session.newChatProjectId || defaultProjectId();
        if (projectSelect.value) session.newChatProjectId = projectSelect.value;
        projectSelect.addEventListener('change', () => {
            session.newChatProjectId = projectSelect.value;
        });
    }

    const form = root.querySelector('#ai-composer');
    if (form) {
        form.addEventListener('submit', (e) => {
            e.preventDefault();
            sendMessage();
        });
    }

    const input = root.querySelector('#ai-input');
    if (input) {
        input.addEventListener('input', () => {
            const chatId = session.activeChatId;
            if (chatId) getChatState(chatId).draft = input.value;
            autoResizeTextarea(input);
        });
        input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
                e.preventDefault();
                sendMessage();
            }
        });
    }

    const issueInput = root.querySelector('#ai-issue-input');
    if (issueInput) {
        issueInput.addEventListener('input', () => {
            const chatId = session.activeChatId;
            if (chatId) getChatState(chatId).issueId = issueInput.value;
        });
    }
}

export async function renderAiView(container) {
    container.style.padding = '0';
    container.innerHTML = `<div class="ai-loading-page"><div class="spinner"></div></div>`;

    const [statusRes, chatsRes, projectsRes] = await Promise.all([
        api('/api/ai/status'),
        api('/api/ai/chats'),
        api('/api/settings/projects'),
    ]);

    if (statusRes.status === 401 || chatsRes.status === 401) {
        container.innerHTML = `<div class="ai-loading-page"><div class="ai-notice">Session expired. Please sign in again.</div></div>`;
        return;
    }
    session.status = statusRes.status === 200 ? statusRes.data : null;
    session.chats = (chatsRes.status === 200 && chatsRes.data && Array.isArray(chatsRes.data.chats)) ? chatsRes.data.chats : [];
    session.historyTtlHours = (chatsRes.data && chatsRes.data.history_ttl_hours) || 24;
    session.projects = Array.isArray(projectsRes.data) ? projectsRes.data : [];

    // Preserve the active chat across navigations if it still exists.
    if (session.activeChatId && !findChat(session.activeChatId)) {
        session.activeChatId = null;
    }
    if (!session.activeChatId && session.chats.length > 0) {
        session.activeChatId = session.chats[0].id;
    }
    if (!session.newChatProjectId) {
        session.newChatProjectId = defaultProjectId();
    }

    container.innerHTML = chatShellHtml();

    const root = container.querySelector('#ai-root');
    session.root = root;
    wireEvents(root);

    const pageContext = root.querySelector('#ai-page-context');
    if (pageContext) {
        const urlParams = new URLSearchParams(window.location.search);
        const issueFromUrl = urlParams.get('issue') || '';
        pageContext.textContent = `Page: ${window.location.pathname}${issueFromUrl ? ` · issue #${issueFromUrl}` : ''}`;
        if (issueFromUrl && session.activeChatId && !getChatState(session.activeChatId).issueId) {
            getChatState(session.activeChatId).issueId = issueFromUrl;
        }
    }

    // Pre-select issue context if the user came from an issue URL.
    const urlParams = new URLSearchParams(window.location.search);
    const issueFromUrl = urlParams.get('issue') || '';
    if (issueFromUrl && session.activeChatId) {
        const st = getChatState(session.activeChatId);
        if (!st.issueId) st.issueId = issueFromUrl;
    }

    renderAll();

    if (session.activeChatId) {
        const st = getChatState(session.activeChatId);
        if (!st.loaded) await loadChat(session.activeChatId);
    }
}
