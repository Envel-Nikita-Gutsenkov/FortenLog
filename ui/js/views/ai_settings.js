import { escapeHtml, escapeAttr } from '../utils.js';
import { api } from '../api.js';

const state = {
    config: null,
    providers: [],
    models: [],
    modelsLoaded: false,
    modelsError: '',
    root: null,
    testResult: null,
    testing: false,
    saving: false,
    loadingModels: false,
    usage: null,
    usagePeriod: 'month',
    usageFrom: '',
    usageTo: '',
    usageScope: 'mine',
    usageLoading: false,
    usageError: '',
};

function fmtNumber(n) {
    return (Number(n) || 0).toLocaleString('en-US');
}

function fmtDate(value) {
    if (!value) return '';
    const d = new Date(value);
    if (Number.isNaN(d.getTime())) return String(value);
    return d.toLocaleString();
}

function providerById(id) {
    return state.providers.find(p => p.id === id) || null;
}

function field(label, inputHtml, hint) {
    return `<div class="form-group">
        <label class="form-label">${label}</label>
        ${inputHtml}
        ${hint ? `<span class="form-hint">${hint}</span>` : ''}
    </div>`;
}

function selectionOptions(providers, current) {
    return providers.map(p =>
        `<option value="${escapeAttr(p.id)}"${p.id === current ? ' selected' : ''}>${escapeHtml(p.label)}</option>`
    ).join('');
}

function modelOptionsHtml() {
    if (state.modelsError) {
        return `<div class="ai-model-error">${escapeHtml(state.modelsError)}</div>`;
    }
    if (state.loadingModels) {
        return `<div class="ai-model-loading"><div class="spinner spinner-sm"></div> Loading models…</div>`;
    }
    if (!state.modelsLoaded) {
        return `<div class="ai-model-hint">Click “Load models” to fetch the provider's model list, or type a model ID manually.</div>`;
    }
    if (state.models.length === 0) {
        return `<div class="ai-model-hint">No models returned by the provider. Type the model ID manually.</div>`;
    }
    return state.models.map(m => {
        const id = m.id || '';
        const name = m.name && m.name !== id ? m.name : '';
        const desc = m.description || '';
        const ctx = m.context_length ? `ctx ${fmtNumber(m.context_length)}` : '';
        return `<button type="button" class="ai-model-option" data-model-id="${escapeAttr(id)}">
            <span class="ai-model-option-id">${escapeHtml(id)}</span>
            ${name ? `<span class="ai-model-option-name">${escapeHtml(name)}</span>` : ''}
            ${ctx ? `<span class="ai-model-option-meta">${escapeHtml(ctx)}</span>` : ''}
            ${desc ? `<span class="ai-model-option-desc">${escapeHtml(desc)}</span>` : ''}
        </button>`;
    }).join('');
}

function settingsHtml() {
    const cfg = state.config || {};
    const providers = state.providers;
    const provider = cfg.provider || 'openai-compatible';
    const preset = providerById(provider);
    const effectiveBase = cfg.effective_base_url || (preset && preset.default_base_url) || '';

    return `
    <div class="ai-settings-root" id="ai-settings-root">
        <div class="view-header">
            <div>
                <h1 class="view-title">AI Settings</h1>
                <p class="view-subtitle">Provider connection, models, safety limits and token usage</p>
            </div>
            <div class="ai-settings-header-actions">
                <button type="button" class="btn" id="ai-btn-test" ${state.testing ? 'disabled' : ''}>${state.testing ? 'Testing…' : 'Test connection'}</button>
                <button type="button" class="btn btn-primary" id="ai-btn-save" ${state.saving ? 'disabled' : ''}>${state.saving ? 'Saving…' : 'Save settings'}</button>
            </div>
        </div>

        ${state.testResult ? `<div class="ai-test-result ${state.testResult.ok ? 'success' : 'error'}">${escapeHtml(formatTestResult(state.testResult))}</div>` : ''}

        <div class="ai-settings-grid">
            <section class="ai-settings-card">
                <h2 class="ai-settings-section-title">Provider &amp; model</h2>
                ${field('Enable AI assistant', `<label class="ai-checkbox-row"><input type="checkbox" id="ai-enabled" ${cfg.enabled ? 'checked' : ''}> <span>Active for all users</span></label>`)}

                ${field('Provider', `<select id="ai-provider" class="form-select">${selectionOptions(providers, provider)}</select>`, preset ? escapeHtml(preset.notes || '') : '')}

                ${field('Base URL', `<input type="url" id="ai-base-url" class="form-input" value="${escapeAttr(cfg.base_url || '')}" placeholder="${escapeAttr(effectiveBase || 'https://api.openai.com/v1')}" autocomplete="off">`, 'Leave empty to use the provider default. Any OpenAI-compatible or Anthropic-compatible endpoint works.')}

                ${field('API format', `<select id="ai-api-format" class="form-select">
                    <option value="auto"${(cfg.api_format || 'auto') === 'auto' ? ' selected' : ''}>Auto-detect</option>
                    <option value="chat"${cfg.api_format === 'chat' ? ' selected' : ''}>OpenAI chat completions</option>
                    <option value="messages"${cfg.api_format === 'messages' ? ' selected' : ''}>Anthropic messages</option>
                </select>`)}

                ${field('Model', `<div class="ai-model-picker">
                    <input type="text" id="ai-model" class="form-input" value="${escapeAttr(cfg.model || '')}" placeholder="e.g. syn:large:text or gpt-4o-mini" autocomplete="off">
                    <div class="ai-model-toolbar">
                        <input type="text" id="ai-model-search" class="form-input ai-model-search" placeholder="Search models…" autocomplete="off">
                        <button type="button" class="btn btn-sm" id="ai-btn-load-models" ${state.loadingModels ? 'disabled' : ''}>${state.loadingModels ? 'Loading…' : 'Load models'}</button>
                    </div>
                    <div class="ai-model-options" id="ai-model-options">${modelOptionsHtml()}</div>
                </div>`, 'Pick a model from the list or enter its identifier manually.')}

                ${field('API key', `<input type="password" id="ai-api-key" class="form-input" placeholder="${cfg.has_api_key ? '•••••••• saved — leave blank to keep' : 'Enter API key'}" autocomplete="new-password">
                    ${cfg.has_api_key ? `<label class="ai-checkbox-row"><input type="checkbox" id="ai-clear-api-key"> <span>Remove saved API key</span></label>` : ''}`, 'Stored encrypted on the server. Never returned by the API, logs or the UI.')}

                ${field('GitHub token', `<input type="password" id="ai-github-token" class="form-input" placeholder="${cfg.has_github_token ? '•••••••• saved — leave blank to keep' : 'Optional token for private repositories'}" autocomplete="new-password">
                    ${cfg.has_github_token ? `<label class="ai-checkbox-row"><input type="checkbox" id="ai-clear-github-token"> <span>Remove saved GitHub token</span></label>` : ''}`, 'Used read-only for project GitHub repositories (code context for the assistant). Public repos work without a token at a lower rate limit.')}
            </section>

            <section class="ai-settings-card">
                <h2 class="ai-settings-section-title">Limits &amp; behaviour</h2>
                <div class="ai-settings-row">
                    ${field('Context token limit', `<input type="number" id="ai-context-token-limit" class="form-input" min="2000" max="2000000" value="${escapeAttr(Number(cfg.context_token_limit) || 0)}">`, 'Conversation context budget before auto-compaction (2000–2000000)')}
                    ${field('Auto-compact threshold (%)', `<input type="number" id="ai-compact-threshold" class="form-input" min="40" max="95" value="${escapeAttr(Number(cfg.compact_threshold_percent) || 0)}">`, 'Compact when context usage reaches this share (40–95)')}
                </div>
                <div class="ai-settings-row">
                    ${field('Monthly token limit', `<input type="number" id="ai-monthly-token-limit" class="form-input" min="0" max="10000000000" value="${escapeAttr(Number(cfg.monthly_token_limit) || 0)}">`, '0 = unlimited. Requests are rejected once reached.')}
                    ${field('Max output tokens', `<input type="number" id="ai-max-output-tokens" class="form-input" min="64" max="32768" value="${escapeAttr(Number(cfg.max_output_tokens) || 0)}">`, 'Upper bound for a single model response (64–32768)')}
                </div>
                <div class="ai-settings-row">
                    ${field('Chat history TTL (hours)', `<input type="number" id="ai-history-ttl" class="form-input" min="0" max="8760" value="${escapeAttr(Number(cfg.history_ttl_hours) || 0)}">`, 'Messages older than this are hidden from chats; 0 disables expiry')}
                    ${field('Rollback window (minutes)', `<input type="number" id="ai-rollback-window" class="form-input" min="1" max="525600" value="${escapeAttr(Number(cfg.rollback_window_minutes) || 0)}">`, 'How long accepted dashboard changes can be reverted')}
                </div>
                <div class="ai-settings-row">
                    ${field('Max tool rounds', `<input type="number" id="ai-max-tool-rounds" class="form-input" min="1" max="20" value="${escapeAttr(Number(cfg.max_tool_rounds) || 0)}">`, 'Tool-call iterations per user message (1–20)')}
                    ${field('Max history messages', `<input type="number" id="ai-max-history-messages" class="form-input" min="4" max="500" value="${escapeAttr(Number(cfg.max_history_messages) || 0)}">`, 'Newest messages kept in each model request (4–500)')}
                </div>
                <div class="ai-settings-row">
                    ${field('Request timeout (seconds)', `<input type="number" id="ai-timeout-sec" class="form-input" min="5" max="3600" value="${escapeAttr(Number(cfg.timeout_sec) || 0)}">`)}
                    ${field('User-Agent', `<input type="text" id="ai-user-agent" class="form-input" value="${escapeAttr(cfg.user_agent || '')}">`)}
                </div>
                ${field('Zero data retention', `<label class="ai-checkbox-row"><input type="checkbox" id="ai-zdr" ${cfg.zdr ? 'checked' : ''}> <span>Send provider-specific zero-data-retention headers (supported by some providers)</span></label>`)}
                ${field('Custom system prompt', `<textarea id="ai-system-prompt" class="form-input form-textarea" rows="4" placeholder="Optional extra instructions appended to the built-in prompt">${escapeHtml(cfg.system_prompt || '')}</textarea>`, 'The built-in prompt describes the app UI and tool usage; extra instructions are appended.')}
            </section>
        </div>

        <section class="ai-settings-card ai-usage-card" id="ai-usage-card">
            <div class="ai-usage-head">
                <h2 class="ai-settings-section-title">Token usage</h2>
                <div class="ai-usage-controls">
                    ${['day', '7d', '30d', 'month', 'custom'].map(p => `
                        <button type="button" class="btn btn-sm ${state.usagePeriod === p ? 'btn-primary' : 'btn-ghost'}" data-usage-period="${p}">${p === 'day' ? 'Today' : p === 'month' ? 'This month' : p === 'custom' ? 'Custom' : 'Last ' + p}</button>
                    `).join('')}
                </div>
            </div>
            <div class="ai-usage-filter">
                <div class="ai-usage-custom" id="ai-usage-custom" style="display:${state.usagePeriod === 'custom' ? 'flex' : 'none'};">
                    <label class="form-label" for="ai-usage-from">From</label>
                    <input type="date" id="ai-usage-from" class="form-input" value="${escapeAttr(state.usageFrom)}">
                    <label class="form-label" for="ai-usage-to">To</label>
                    <input type="date" id="ai-usage-to" class="form-input" value="${escapeAttr(state.usageTo)}">
                    <button type="button" class="btn btn-sm btn-primary" id="ai-usage-apply">Apply</button>
                </div>
                <div class="ai-usage-scope">
                    <label class="form-label" for="ai-usage-scope">Scope</label>
                    <select id="ai-usage-scope" class="form-select">
                        <option value="mine"${state.usageScope === 'mine' ? ' selected' : ''}>My usage</option>
                        <option value="all"${state.usageScope === 'all' ? ' selected' : ''}>All users</option>
                    </select>
                </div>
                <div class="ai-usage-budget" id="ai-usage-budget"></div>
            </div>
            <div id="ai-usage-body">${usageBodyHtml()}</div>
        </section>
    </div>`;
}

function formatTestResult(result) {
    if (!result) return '';
    if (result.ok) {
        const parts = [`Connection OK (${result.method || 'ok'})`];
        if (result.model_count !== undefined) parts.push(`${result.model_count} models available`);
        if (result.latency_ms !== undefined) parts.push(`${result.latency_ms} ms`);
        if (result.model) parts.push(`model: ${result.model}`);
        if (result.reply) parts.push(`reply: ${result.reply}`);
        return parts.join(' · ');
    }
    return `Connection failed: ${result.error || 'unknown error'}${result.models_error ? ` (models: ${result.models_error})` : ''}`;
}

function usageTableHtml(title, keyName, rows) {
    if (!rows || rows.length === 0) return '';
    return `<div class="ai-usage-table-wrap">
        <div class="ai-usage-table-title">${escapeHtml(title)}</div>
        <table class="ai-usage-table">
            <thead><tr>
                <th>${escapeHtml(keyName)}</th><th>Calls</th><th>Errors</th>
                <th>Prompt</th><th>Completion</th><th>Cached</th><th>Total</th>
            </tr></thead>
            <tbody>
                ${rows.map(r => `<tr>
                    <td>${escapeHtml(String(r[keyName.toLowerCase()] !== undefined ? r[keyName.toLowerCase()] : (r[keyName] !== undefined ? r[keyName] : '')))}</td>
                    <td>${fmtNumber(r.calls)}</td>
                    <td>${fmtNumber(r.errors)}</td>
                    <td>${fmtNumber(r.prompt_tokens)}</td>
                    <td>${fmtNumber(r.completion_tokens)}</td>
                    <td>${fmtNumber(r.cached_tokens)}</td>
                    <td>${fmtNumber(r.total_tokens)}</td>
                </tr>`).join('')}
            </tbody>
        </table>
    </div>`;
}

function usageBodyHtml() {
    if (state.usageLoading) {
        return `<div class="ai-usage-loading"><div class="spinner spinner-sm"></div> Loading usage…</div>`;
    }
    if (state.usageError) {
        return `<div class="ai-error">${escapeHtml(state.usageError)}</div>`;
    }
    const usage = state.usage;
    if (!usage) {
        return `<div class="ai-model-hint">Usage statistics will appear here.</div>`;
    }
    const t = usage.totals || {};
    const period = usage.period || {};
    const budget = usage.budget || {};
    const budgetPct = budget.unlimited ? 0 : Math.max(0, Math.min(100, Number(budget.used_percent) || 0));
    const budgetHtml = budget.unlimited
        ? `<span class="ai-budget-text">${fmtNumber(budget.used)} tokens this month · no monthly limit</span>`
        : `<div class="ai-budget-bar"><div class="ai-budget-fill${budgetPct >= 90 ? ' ai-budget-warn' : budgetPct >= 75 ? ' ai-budget-mid' : ''}" style="width:${budgetPct}%;"></div></div>
           <span class="ai-budget-text">${fmtNumber(budget.used)} / ${fmtNumber(budget.limit)} tokens this month (${escapeHtml(String(budget.used_percent))}%)</span>`;

    return `
        <div class="ai-usage-budget-line">${budgetHtml}</div>
        <div class="ai-usage-period-line">${escapeHtml(period.label || '')} · ${escapeHtml(fmtDate(period.from))} → ${escapeHtml(fmtDate(period.to))} · scope: ${escapeHtml(period.scope || 'mine')}</div>
        <div class="ai-usage-stats">
            <div class="ai-stat"><span class="ai-stat-label">Calls</span><span class="ai-stat-value">${fmtNumber(t.calls)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Success / errors</span><span class="ai-stat-value">${fmtNumber(t.success)} / ${fmtNumber(t.errors)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Prompt tokens</span><span class="ai-stat-value">${fmtNumber(t.prompt_tokens)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Completion tokens</span><span class="ai-stat-value">${fmtNumber(t.completion_tokens)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Cached tokens</span><span class="ai-stat-value">${fmtNumber(t.cached_tokens)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Cache creation</span><span class="ai-stat-value">${fmtNumber(t.cache_creation_tokens)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Total tokens</span><span class="ai-stat-value">${fmtNumber(t.total_tokens)}</span></div>
            <div class="ai-stat"><span class="ai-stat-label">Cache hit rate</span><span class="ai-stat-value">${escapeHtml(String(t.cache_hit_percent || 0))}%</span></div>
        </div>
        ${usageTableHtml('By model', 'model', usage.by_model)}
        ${usageTableHtml('By provider', 'provider', usage.by_provider)}
        ${usageTableHtml('By kind', 'kind', usage.by_kind)}
        ${usageTableHtml('By day', 'day', usage.by_day)}
        ${usageTableHtml('By user', 'user', usage.by_user)}
    `;
}

function updateUsageCard() {
    const root = state.root;
    if (!root) return;
    const body = root.querySelector('#ai-usage-body');
    if (body) body.innerHTML = usageBodyHtml();
    root.querySelectorAll('[data-usage-period]').forEach(btn => {
        const active = btn.dataset.usagePeriod === state.usagePeriod;
        btn.classList.toggle('btn-primary', active);
        btn.classList.toggle('btn-ghost', !active);
    });
    const custom = root.querySelector('#ai-usage-custom');
    if (custom) custom.style.display = state.usagePeriod === 'custom' ? 'flex' : 'none';
    const budget = root.querySelector('#ai-usage-budget');
    if (budget && state.usage) budget.innerHTML = '';
}

function readFormPayload() {
    const root = state.root;
    const val = (id) => {
        const el = root.querySelector(id);
        return el ? el.value : '';
    };
    const checked = (id) => {
        const el = root.querySelector(id);
        return el ? Boolean(el.checked) : false;
    };
    const num = (id, fallback) => {
        const raw = val(id);
        if (raw === '' || raw === null || raw === undefined) return fallback;
        const n = Number(raw);
        return Number.isFinite(n) ? Math.trunc(n) : fallback;
    };
    const cfg = state.config || {};
    const payload = {
        enabled: checked('#ai-enabled'),
        provider: val('#ai-provider'),
        base_url: val('#ai-base-url').trim(),
        model: val('#ai-model').trim(),
        api_format: val('#ai-api-format'),
        zdr: checked('#ai-zdr'),
        user_agent: val('#ai-user-agent').trim(),
        system_prompt: val('#ai-system-prompt'),
        timeout_sec: num('#ai-timeout-sec', cfg.timeout_sec),
        max_output_tokens: num('#ai-max-output-tokens', cfg.max_output_tokens),
        context_token_limit: num('#ai-context-token-limit', cfg.context_token_limit),
        compact_threshold_percent: num('#ai-compact-threshold', cfg.compact_threshold_percent),
        history_ttl_hours: num('#ai-history-ttl', cfg.history_ttl_hours),
        monthly_token_limit: num('#ai-monthly-token-limit', cfg.monthly_token_limit),
        rollback_window_minutes: num('#ai-rollback-window', cfg.rollback_window_minutes),
        max_tool_rounds: num('#ai-max-tool-rounds', cfg.max_tool_rounds),
        max_history_messages: num('#ai-max-history-messages', cfg.max_history_messages),
    };
    const apiKey = root.querySelector('#ai-api-key');
    if (apiKey && apiKey.value.trim()) {
        payload.api_key = apiKey.value.trim();
    }
    if (root.querySelector('#ai-clear-api-key') && checked('#ai-clear-api-key')) {
        payload.clear_api_key = true;
    }
    const gh = root.querySelector('#ai-github-token');
    if (gh && gh.value.trim()) {
        payload.github_token = gh.value.trim();
    }
    if (root.querySelector('#ai-clear-github-token') && checked('#ai-clear-github-token')) {
        payload.clear_github_token = true;
    }
    return payload;
}

function ephemeralOverrides() {
    // For test/models: only fields relevant to the connection, never "clear" flags.
    const payload = readFormPayload();
    delete payload.clear_api_key;
    delete payload.clear_github_token;
    if (payload.api_key === undefined) delete payload.api_key;
    return {
        provider: payload.provider,
        base_url: payload.base_url,
        model: payload.model,
        api_format: payload.api_format,
        zdr: payload.zdr,
        user_agent: payload.user_agent,
        timeout_sec: payload.timeout_sec,
        ...(payload.api_key ? { api_key: payload.api_key } : {}),
    };
}

async function loadModels() {
    const root = state.root;
    if (!root) return;
    const searchEl = root.querySelector('#ai-model-search');
    const saveSearch = searchEl ? searchEl.value : '';
    state.loadingModels = true;
    state.modelsError = '';
    renderModelOptions();
    const res = await api('/api/ai/models', {
        method: 'POST',
        body: JSON.stringify(ephemeralOverrides()),
    });
    state.loadingModels = false;
    if (res.status === 200 && res.data && Array.isArray(res.data.models)) {
        state.models = res.data.models;
        state.modelsLoaded = true;
        state.modelsError = '';
    } else {
        state.modelsError = res.error || `Failed to load models (${res.status})`;
        state.modelsLoaded = false;
        state.models = [];
    }
    renderModelOptions(saveSearch || (searchEl ? searchEl.value : ''));
}

function renderModelOptions(searchText) {
    const root = state.root;
    if (!root) return;
    const options = root.querySelector('#ai-model-options');
    if (!options) return;
    const q = String(searchText || '').trim().toLowerCase();
    if (state.modelsLoaded && state.models.length > 0) {
        // Temporarily store full list, render filtered subset.
        const all = state.models;
        state.models = q
            ? all.filter(m => {
                const hay = `${m.id || ''} ${m.name || ''} ${m.description || ''} ${m.hugging_face_id || ''}`.toLowerCase();
                return hay.includes(q);
            })
            : all;
        options.innerHTML = modelOptionsHtml();
        state.models = all;
    } else {
        options.innerHTML = modelOptionsHtml();
    }
    const loadBtn = root.querySelector('#ai-btn-load-models');
    if (loadBtn) {
        loadBtn.disabled = state.loadingModels;
        loadBtn.textContent = state.loadingModels ? 'Loading…' : 'Load models';
    }
}

async function saveSettings() {
    const root = state.root;
    if (!root) return;
    state.saving = true;
    const btn = root.querySelector('#ai-btn-save');
    if (btn) {
        btn.disabled = true;
        btn.textContent = 'Saving…';
    }
    const res = await api('/api/ai/config', {
        method: 'POST',
        body: JSON.stringify(readFormPayload()),
    });
    state.saving = false;
    if (res.status === 200 && res.data && !res.data.error) {
        state.config = res.data;
        if (res.data.providers) state.providers = res.data.providers;
        alert('AI settings saved.');
        renderAll();
    } else if (btn) {
        btn.disabled = false;
        btn.textContent = 'Save settings';
        alert(`Failed to save AI settings: ${res.error || res.status}`);
    }
}

async function testConnection() {
    const root = state.root;
    if (!root) return;
    state.testing = true;
    renderTestButtons();
    const res = await api('/api/ai/test', {
        method: 'POST',
        body: JSON.stringify(ephemeralOverrides()),
    });
    state.testing = false;
    if (res.data && typeof res.data === 'object') {
        if (res.data.ok !== undefined) {
            state.testResult = res.data;
        } else {
            state.testResult = { ok: false, error: res.error || res.data.error || 'Test failed' };
        }
    } else {
        state.testResult = { ok: false, error: res.error || `Test failed (${res.status})` };
    }
    renderAll();
}

function renderTestButtons() {
    const root = state.root;
    if (!root) return;
    const testBtn = root.querySelector('#ai-btn-test');
    if (testBtn) {
        testBtn.disabled = state.testing;
        testBtn.textContent = state.testing ? 'Testing…' : 'Test connection';
    }
    const saveBtn = root.querySelector('#ai-btn-save');
    if (saveBtn) {
        saveBtn.disabled = state.saving;
        saveBtn.textContent = state.saving ? 'Saving…' : 'Save settings';
    }
}

async function loadUsage() {
    state.usageLoading = true;
    state.usageError = '';
    updateUsageCard();
    const params = new URLSearchParams();
    params.set('period', state.usagePeriod);
    params.set('scope', state.usageScope);
    if (state.usagePeriod === 'custom') {
        if (state.usageFrom) params.set('from', state.usageFrom);
        if (state.usageTo) params.set('to', state.usageTo);
    }
    const res = await api(`/api/ai/usage?${params.toString()}`);
    state.usageLoading = false;
    if (res.status === 200 && res.data) {
        state.usage = res.data;
    } else {
        state.usageError = res.error || `Failed to load usage (${res.status})`;
    }
    updateUsageCard();
}

function renderAll() {
    const root = state.root;
    if (!root) return;
    // Preserve scroll position roughly.
    const scrollY = window.scrollY;
    const container = root.parentElement;
    if (!container) return;
    container.innerHTML = settingsHtml();
    state.root = container.querySelector('#ai-settings-root');
    wireEvents(state.root);
    window.scrollTo(0, scrollY);
}

function wireEvents(root) {
    if (!root) return;

    root.addEventListener('click', (e) => {
        const periodBtn = e.target.closest('[data-usage-period]');
        if (periodBtn) {
            state.usagePeriod = periodBtn.dataset.usagePeriod;
            updateUsageCard();
            if (state.usagePeriod !== 'custom' || (state.usageFrom && state.usageTo)) {
                loadUsage();
            }
            return;
        }
        const modelBtn = e.target.closest('[data-model-id]');
        if (modelBtn) {
            const modelInput = root.querySelector('#ai-model');
            if (modelInput) {
                modelInput.value = modelBtn.dataset.modelId || '';
                modelInput.focus();
            }
            return;
        }
        const target = e.target.closest('[data-ai-settings-action]');
        if (!target) return;
        const action = target.dataset.aiSettingsAction;
        if (action === 'save') saveSettings();
        else if (action === 'test') testConnection();
        else if (action === 'load-models') loadModels();
        else if (action === 'usage-apply') {
            const fromEl = root.querySelector('#ai-usage-from');
            const toEl = root.querySelector('#ai-usage-to');
            state.usageFrom = fromEl ? fromEl.value : '';
            state.usageTo = toEl ? toEl.value : '';
            if (!state.usageFrom || !state.usageTo) {
                alert('Choose both a start and end date for the custom period.');
                return;
            }
            loadUsage();
        }
    });

    const saveBtn = root.querySelector('#ai-btn-save');
    if (saveBtn) saveBtn.addEventListener('click', () => saveSettings());
    const testBtn = root.querySelector('#ai-btn-test');
    if (testBtn) testBtn.addEventListener('click', () => testConnection());
    const loadModelsBtn = root.querySelector('#ai-btn-load-models');
    if (loadModelsBtn) loadModelsBtn.addEventListener('click', () => loadModels());
    const applyBtn = root.querySelector('#ai-usage-apply');
    if (applyBtn) {
        applyBtn.addEventListener('click', () => {
            const fromEl = root.querySelector('#ai-usage-from');
            const toEl = root.querySelector('#ai-usage-to');
            state.usageFrom = fromEl ? fromEl.value : '';
            state.usageTo = toEl ? toEl.value : '';
            if (!state.usageFrom || !state.usageTo) {
                alert('Choose both a start and end date for the custom period.');
                return;
            }
            loadUsage();
        });
    }

    const providerSelect = root.querySelector('#ai-provider');
    if (providerSelect) {
        providerSelect.addEventListener('change', () => {
            const preset = providerById(providerSelect.value);
            const baseInput = root.querySelector('#ai-base-url');
            const fmtSelect = root.querySelector('#ai-api-format');
            if (baseInput && preset) baseInput.value = preset.default_base_url || '';
            if (fmtSelect && preset) fmtSelect.value = preset.default_api_format || 'auto';
            const modelInput = root.querySelector('#ai-model');
            if (modelInput) modelInput.placeholder = preset ? `Model ID for ${preset.label}` : 'Model ID';
        });
    }

    const searchInput = root.querySelector('#ai-model-search');
    if (searchInput) {
        searchInput.addEventListener('input', () => renderModelOptions(searchInput.value));
    }

    const scopeSelect = root.querySelector('#ai-usage-scope');
    if (scopeSelect) {
        scopeSelect.addEventListener('change', () => {
            state.usageScope = scopeSelect.value === 'all' ? 'all' : 'mine';
            loadUsage();
        });
    }
}

export async function renderAiSettings(container) {
    container.innerHTML = `<div class="view-header"><div><h1 class="view-title">AI Settings</h1><p class="view-subtitle">Loading…</p></div></div>
        <div class="loading-spinner-wrap"><div class="spinner"></div></div>`;

    const res = await api('/api/ai/config');
    if (res.status === 403) {
        container.innerHTML = `<div class="ai-notice">Administrator access is required to manage AI settings.</div>`;
        return;
    }
    if (res.status !== 200 || !res.data) {
        container.innerHTML = `<div class="ai-notice">Failed to load AI settings: ${escapeHtml(res.error || String(res.status))}</div>`;
        return;
    }
    state.config = res.data;
    state.providers = Array.isArray(res.data.providers) ? res.data.providers : [];
    if (!state.providers.length) {
        const provRes = await api('/api/ai/providers');
        if (provRes.status === 200 && provRes.data && Array.isArray(provRes.data.providers)) {
            state.providers = provRes.data.providers;
        }
    }
    const admin = window.store && window.store.currentUser && window.store.currentUser.is_admin;
    if (!admin) state.usageScope = 'mine';

    state.testResult = null;
    state.models = [];
    state.modelsLoaded = false;
    state.modelsError = '';
    state.usage = null;
    state.usageError = '';
    container.innerHTML = settingsHtml();
    state.root = container.querySelector('#ai-settings-root');
    wireEvents(state.root);
    loadUsage();
}
