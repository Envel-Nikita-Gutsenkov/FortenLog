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

function messagesHtml(chatId) {
    const st = getChatState(chatId);
    const chat = findChat(chatId);
    const rows = [];
    const visible = (st.messages || []).filter(m => {
        if (m.role === 'tool') return false;
        if (m.role !== 'user' && m.role !== 'assistant') return false;
        if (m.role === 'assistant' && !String(m.content || '').trim()) return false;
        return true;
    });

    if (visible.length === 0 && !st.loading && !st.sending) {
        rows.push(`
            <div class="ai-welcome">
                <div class="ai-welcome-title">AI Assistant</div>
                <div class="ai-welcome-text">Ask about issues and events in <strong>${escapeHtml(chat ? projectName(chat.project_id) : 'this project')}</strong>, how to use FortenLog, or ask me to create and edit custom dashboards. Dashboard changes are proposed first — you Accept or Reject them, and accepted changes can be reverted for a limited time.</div>
            </div>`);
    }

    for (const m of visible) {
        if (m.role === 'user') {
            rows.push(`<div class="ai-msg ai-msg-user"><div class="ai-bubble">${escapeHtml(m.content)}</div><div class="ai-msg-time">${escapeHtml(fmtTime(m.created_at))}</div></div>`);
        } else {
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
        rows.push(`<div class="ai-thinking"><div class="spinner spinner-sm"></div> Thinking…</div>`);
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

function renderChatPane() {
    const root = session.root;
    if (!root) return;
    const messagesEl = root.querySelector('#ai-messages');
    if (messagesEl) {
        const chatId = session.activeChatId;
        messagesEl.innerHTML = chatId ? messagesHtml(chatId) : '';
        messagesEl.scrollTop = messagesEl.scrollHeight;
    }
    const chatListItem = root.querySelector('.ai-chat-item.active');
    updateComposerState();
}

function updateComposerState() {
    const root = session.root;
    if (!root) return;
    const chatId = session.activeChatId;
    const st = chatId ? getChatState(chatId) : null;
    const input = root.querySelector('#ai-input');
    const btn = root.querySelector('#ai-send-btn');
    const issueInput = root.querySelector('#ai-issue-input');
    const chat = chatId ? findChat(chatId) : null;
    if (input && document.activeElement !== input) {
        input.value = st ? (st.draft || '') : '';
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
        btn.disabled = !canSend || (st && st.sending);
        btn.textContent = st && st.sending ? 'Sending…' : 'Send';
    }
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
    if (emptyPane) emptyPane.style.display = chat ? 'none' : '';
    if (chatPane) chatPane.style.display = chat ? '' : 'none';
    renderChatPane();
}

function chatShellHtml() {
    const projects = session.projects || [];
    const projectOptions = projects.map(p =>
        `<option value="${escapeAttr(p.id)}">${escapeHtml(p.name)}</option>`).join('');
    const selectedNew = session.newChatProjectId || defaultProjectId();
    const canCreate = projects.length > 0 && Boolean(session.status && session.status.enabled && session.status.configured);
    return `
    <div class="ai-layout" id="ai-root">
        <aside class="ai-chats-panel">
            <div class="ai-panel-head">
                <div class="ai-panel-title">Chats</div>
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
                            <textarea id="ai-input" class="form-input ai-textarea" rows="3" placeholder="Ask a question…"></textarea>
                            <button type="submit" class="btn btn-primary" id="ai-send-btn">Send</button>
                        </div>
                        <div class="ai-composer-hint">Enter to send · Shift+Enter for a new line</div>
                    </form>
                </div>
            </div>
        </section>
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

async function loadChat(chatId) {
    const st = getChatState(chatId);
    if (st.loading) return;
    st.loading = true;
    st.error = '';
    renderChatPane();
    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}`);
    st.loading = false;
    if (res.status === 200 && res.data) {
        st.messages = Array.isArray(res.data.messages) ? res.data.messages : [];
        st.proposals = Array.isArray(res.data.proposals) ? res.data.proposals : [];
        st.loaded = true;
        if (res.data.chat) {
            const chat = findChat(chatId);
            if (chat) {
                chat.title = res.data.chat.title;
                chat.project_id = res.data.chat.project_id;
            }
        }
    } else {
        st.error = res.error || 'Failed to load chat';
    }
    if (session.activeChatId === chatId) renderChatPane();
}

async function selectChat(chatId) {
    const prevInput = session.root && session.root.querySelector('#ai-input');
    if (prevInput) prevInput.blur();
    session.activeChatId = chatId;
    renderAll();
    const st = getChatState(chatId);
    if (!st.loaded) await loadChat(chatId);
    const input = session.root.querySelector('#ai-input');
    if (input) input.focus();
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
    getChatState(chat.id);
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
    const st = getChatState(chatId);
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

    st.error = '';
    st.sending = true;
    st.draft = '';
    if (input) input.value = '';
    renderAll();

    const res = await api(`/api/ai/chats/${encodeURIComponent(chatId)}/messages`, {
        method: 'POST',
        body: JSON.stringify({
            content,
            project_id: chat.project_id || undefined,
            page,
            issue_id: issueId || undefined,
        }),
    });

    st.sending = false;
    if (res.status === 200 && res.data) {
        const payload = res.data;
        // Server returns the assistant message; append the user message locally
        // (the chat is reloaded on next open, this keeps the live view in sync).
        st.messages = (st.messages || []).concat([{
            id: `local-user-${Date.now()}`,
            role: 'user',
            content,
            created_at: new Date().toISOString(),
        }]);
        if (payload.message) {
            st.messages.push(payload.message);
        }
        if (Array.isArray(payload.proposals) && payload.proposals.length > 0) {
            const existing = new Map((st.proposals || []).map(p => [p.id, p]));
            for (const p of payload.proposals) existing.set(p.id, p);
            st.proposals = Array.from(existing.values());
        }
        if (payload.budget && session.status) {
            session.status.budget = payload.budget;
        }
        await refreshChats();
    } else {
        st.error = res.error || `Request failed (${res.status})`;
        st.draft = content;
    }
    if (session.activeChatId === chatId) {
        renderAll();
        const inputEl = session.root.querySelector('#ai-input');
        if (inputEl) {
            if (st.draft) inputEl.value = st.draft;
            inputEl.focus();
        }
    } else {
        renderAll();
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
            const chatId = target.dataset.chatId;
            if (chatId) clearChat(chatId);
        } else if (action === 'delete-chat') {
            e.stopPropagation();
            const chatId = target.dataset.chatId;
            if (chatId) deleteChat(chatId);
        } else if (action === 'suggestion') {
            const input = root.querySelector('#ai-input');
            if (input && !input.disabled) {
                input.value = target.dataset.text || '';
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
    container.innerHTML = `<div class="view-header"><div><h1 class="view-title">AI Assistant</h1><p class="view-subtitle">Issues, events and dashboards — with a review step for every change</p></div></div>
        <div class="loading-spinner-wrap"><div class="spinner"></div></div>`;

    const [statusRes, chatsRes, projectsRes] = await Promise.all([
        api('/api/ai/status'),
        api('/api/ai/chats'),
        api('/api/settings/projects'),
    ]);

    if (statusRes.status === 401 || chatsRes.status === 401) {
        container.innerHTML = `<div class="ai-notice">Session expired. Please sign in again.</div>`;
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

    container.innerHTML = `<div class="view-header">
            <div>
                <h1 class="view-title">AI Assistant</h1>
                <p class="view-subtitle">Ask about issues, events and the app UI — or let the assistant build dashboards for you</p>
            </div>
        </div>` + chatShellHtml();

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
