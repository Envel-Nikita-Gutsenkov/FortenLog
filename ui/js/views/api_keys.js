import { escapeHtml, escapeAttr } from '../utils.js';

const SCOPES_META = [
  { id: 'projects:read', label: 'Projects (read)', desc: 'List and read project metadata' },
  { id: 'issues:read',   label: 'Issues (read)',   desc: 'List and read issues in selected projects' },
  { id: 'issues:write',  label: 'Issues (write)',  desc: 'Resolve or reopen issues in selected projects' },
  { id: 'events:read',   label: 'Events (read)',   desc: 'Read raw events and event details' },
  { id: 'stats:read',    label: 'Stats (read)',    desc: 'Project aggregate statistics' },
  { id: 'analytics:read', label: 'Analytics (read)', desc: 'Analytics and release usage data' },
  { id: 'sessions:read', label: 'Sessions (read)', desc: 'Session telemetry data' },
  { id: 'uptime:read',   label: 'Uptime (read)',   desc: 'Uptime monitors and check logs' },
  { id: 'releases:read', label: 'Releases (read)', desc: 'Release metadata' },
];

const ALL_SCOPES = SCOPES_META.map(s => s.id);
const READ_ONLY_SCOPES = ALL_SCOPES.filter(s => s !== 'issues:write');

const SCOPES_BY_ID = Object.fromEntries(SCOPES_META.map(s => [s.id, s]));

let keysCache = [];
let editingKeyId = null;
let revokeTargetId = null;
let rotateTargetId = null;

export async function renderApiKeysView(container) {
  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">API Keys</h1>
        <p class="view-subtitle">Project-scoped access via Bearer token authentication</p>
      </div>
      <button class="btn btn-primary" id="btn-create-key">
        <svg width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
        New API Key
      </button>
    </div>

    <div class="api-keys-info-banner">
      <svg width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>
      <div>
        Keys use <code>Authorization: Bearer flpat_...</code> — scoped access to <code>/v1/</code> endpoints.
        Raw keys are shown <strong>once</strong> at creation or rotation and cannot be retrieved again.
      </div>
    </div>

    <div class="api-keys-table-wrap" id="api-keys-list">
      <div class="loading-spinner-wrap"><div class="spinner"></div></div>
    </div>

    <div id="modal-create-key" class="modal-overlay" style="display:none">
      <div class="modal-box modal-lg">
        <div class="modal-header">
          <h2 id="key-modal-title">Create API Key</h2>
          <button class="modal-close" id="btn-close-create" type="button">&times;</button>
        </div>
        <div class="modal-body">
          <div class="form-group">
            <label class="form-label" for="key-name">Key Name <span class="required">*</span></label>
            <input type="text" id="key-name" class="form-input" placeholder="e.g. CI Monitor, Dashboard Bot" maxlength="128">
          </div>

          <div class="form-group">
            <label class="form-label" for="key-description">Description <span class="form-hint">(optional)</span></label>
            <textarea id="key-description" class="form-input form-textarea" rows="2" maxlength="500" placeholder="What is this key used for?"></textarea>
          </div>

          <div class="form-group">
            <label class="form-label">Projects <span class="required">*</span></label>
            <div class="api-keys-project-list" id="project-checkboxes">
              <div class="loading-spinner-wrap"><div class="spinner spinner-sm"></div></div>
            </div>
          </div>

          <div class="form-group">
            <label class="form-label" for="key-scope-preset">Scope Preset</label>
            <select id="key-scope-preset" class="form-select">
              <option value="readonly">Read Only</option>
              <option value="readwrite">Read &amp; Write</option>
              <option value="custom">Custom</option>
            </select>
          </div>

          <div class="form-group">
            <label class="form-label">Scopes <span class="required">*</span></label>
            <div class="scope-grid">
              ${SCOPES_META.map(s => `
                <label class="scope-card" for="scope-${escapeAttr(s.id)}">
                  <input type="checkbox" id="scope-${escapeAttr(s.id)}" value="${escapeAttr(s.id)}" class="scope-checkbox">
                  <div class="scope-card-content">
                    <span class="scope-name">${escapeHtml(s.label)}</span>
                    <span class="scope-desc">${escapeHtml(s.desc)}</span>
                  </div>
                </label>
              `).join('')}
            </div>
          </div>

          <div class="form-group">
            <label class="form-label" for="key-expiry">Expiry</label>
            <select id="key-expiry" class="form-select">
              <option value="">Permanent (never expires)</option>
              <option value="30">30 days</option>
              <option value="90">90 days</option>
              <option value="180">180 days</option>
              <option value="365">365 days</option>
            </select>
            <span class="form-hint">Permanent keys never expire automatically — revoke them manually if compromised.</span>
          </div>

          <div class="form-group">
            <label class="form-label" for="key-ips">IP Allowlist <span class="form-hint">(optional — one IP or CIDR per line)</span></label>
            <textarea id="key-ips" class="form-input form-textarea" rows="3"
              placeholder="192.168.1.10&#10;10.0.0.0/8"></textarea>
          </div>

          <div id="create-key-error" class="form-error" style="display:none"></div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-ghost" id="btn-cancel-create" type="button">Cancel</button>
          <button class="btn btn-primary" id="btn-submit-create" type="button">Create Key</button>
        </div>
      </div>
    </div>

    <div id="modal-show-key" class="modal-overlay" style="display:none">
      <div class="modal-box">
        <div class="modal-header">
          <h2 id="show-key-title">Your New API Key</h2>
        </div>
        <div class="modal-body">
          <div class="key-reveal-banner">
            <svg width="20" height="20" fill="none" stroke="#f0a03a" stroke-width="2" viewBox="0 0 24 24"><path d="M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg>
            <p id="key-reveal-warning">This key will <strong>never be shown again</strong>. Copy and store it securely now.</p>
          </div>
          <div class="key-display-wrap">
            <code id="key-display-value" class="key-display-code" style="user-select:all"></code>
            <button class="btn-copy-key" id="btn-copy-key" title="Copy to clipboard" type="button">
              <svg width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 01-2-2V4a2 2 0 012-2h9a2 2 0 012 2v1"/></svg>
            </button>
          </div>
          <p id="key-reveal-extra" class="text-muted" style="margin:0"></p>
        </div>
        <div class="modal-footer" style="justify-content:flex-end">
          <button class="btn btn-primary" id="btn-close-reveal" type="button">I've saved my key</button>
        </div>
      </div>
    </div>

    <div id="modal-confirm-revoke" class="modal-overlay" style="display:none">
      <div class="modal-box modal-sm">
        <div class="modal-header">
          <h2>Revoke API Key</h2>
        </div>
        <div class="modal-body">
          <p>Revoke <strong id="revoke-key-name"></strong>? This is irreversible — any integrations using this key will immediately lose access.</p>
          <div id="revoke-key-error" class="form-error" style="display:none"></div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-ghost" id="btn-cancel-revoke" type="button">Cancel</button>
          <button class="btn btn-danger" id="btn-confirm-revoke" type="button">Revoke Key</button>
        </div>
      </div>
    </div>

    <div id="modal-confirm-rotate" class="modal-overlay" style="display:none">
      <div class="modal-box modal-sm">
        <div class="modal-header">
          <h2>Rotate API Key</h2>
        </div>
        <div class="modal-body">
          <p>Rotate <strong id="rotate-key-name"></strong>? A new raw key will be generated and shown once. The existing token is immediately invalidated and any integrations using it will lose access until updated.</p>
          <div id="rotate-key-error" class="form-error" style="display:none"></div>
        </div>
        <div class="modal-footer">
          <button class="btn btn-ghost" id="btn-cancel-rotate" type="button">Cancel</button>
          <button class="btn btn-primary" id="btn-confirm-rotate" type="button">Rotate Key</button>
        </div>
      </div>
    </div>
  `;

  setupEvents(container);
  await loadKeys(container);
}

async function loadKeys(container) {
  const listEl = container.querySelector('#api-keys-list');
  try {
    const res = await fetch('/api/system/api-keys', {
      headers: { 'X-FortenLog-Request': 'true' },
      credentials: 'include',
    });
    if (!res.ok) throw new Error(String(res.status));
    const keys = await res.json();
    keysCache = Array.isArray(keys) ? keys : [];
    renderTable(listEl, keysCache);
  } catch {
    keysCache = [];
    listEl.innerHTML = '<div class="empty-state"><p>Failed to load API keys.</p></div>';
  }
}

function renderTable(el, keys) {
  if (!keys || keys.length === 0) {
    el.innerHTML = `
      <div class="empty-state">
        <svg width="48" height="48" fill="none" stroke="currentColor" stroke-width="1.5" viewBox="0 0 24 24" opacity=".4"><path d="M21 2l-2 2m-7.61 7.61a5.5 5.5 0 11-7.778 7.778 5.5 5.5 0 017.777-7.777zm0 0L15.5 7.5m0 0l3 3L22 7l-3-3m-3.5 3.5L19 4"/></svg>
        <p>No API keys yet. Create one to get started.</p>
      </div>`;
    return;
  }

  el.innerHTML = `
    <table class="data-table">
      <thead>
        <tr>
          <th>Name</th>
          <th>Key Prefix</th>
          <th>Projects</th>
          <th>Scopes</th>
          <th>IP Allowlist</th>
          <th>Expires</th>
          <th>Last Used</th>
          <th>Status</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        ${keys.map(k => `
          <tr data-key-id="${escapeAttr(k.id)}">
            <td class="font-medium">
              <div>${escapeHtml(k.name)}</div>
              ${k.description ? `<div class="text-muted" style="font-weight:400; margin-top:2px;">${escapeHtml(k.description)}</div>` : ''}
              ${k.owner ? `<div class="text-muted" style="font-weight:400; margin-top:2px;">Owner: ${escapeHtml(k.owner)}</div>` : ''}
            </td>
            <td><code class="key-prefix-code">${escapeHtml(k.key_prefix)}...</code></td>
            <td>${renderProjectIds(k.project_ids)}</td>
            <td>${renderScopes(k.scopes)}</td>
            <td>${renderAllowedIps(k.allowed_ips)}</td>
            <td class="text-muted">${k.expires_at ? escapeHtml(formatDate(k.expires_at)) : 'Permanent'}</td>
            <td class="text-muted">${k.last_used_at ? escapeHtml(formatDate(k.last_used_at)) : 'Never'}</td>
            <td>${renderStatus(k.status)}</td>
            <td class="table-actions">
              ${k.status !== 'revoked' ? `
                <button class="btn-icon btn-edit-key" type="button" title="Edit" data-action="edit" data-key-id="${escapeAttr(k.id)}">
                  <svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><path d="M11 4H4a2 2 0 00-2 2v14a2 2 0 002 2h14a2 2 0 002-2v-7"/><path d="M18.5 2.5a2.121 2.121 0 013 3L12 15l-4 1 1-4 9.5-9.5z"/></svg>
                </button>
                <button class="btn-icon btn-rotate-key" type="button" title="Rotate" data-action="rotate" data-key-id="${escapeAttr(k.id)}">
                  <svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 11-2.12-9.36L23 10"/></svg>
                </button>
                <button class="btn-icon btn-danger-icon btn-revoke-key" type="button" title="Revoke" data-action="revoke" data-key-id="${escapeAttr(k.id)}">
                  <svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><line x1="15" y1="9" x2="9" y2="15"/><line x1="9" y1="9" x2="15" y2="15"/></svg>
                </button>` : ''}
            </td>
          </tr>
        `).join('')}
      </tbody>
    </table>`;
}

function renderProjectIds(ids) {
  if (!Array.isArray(ids) || ids.length === 0) return '<span class="text-muted">—</span>';
  if (ids.includes('*')) return '<span class="badge badge-all">All Projects</span>';
  return ids.map(id => `<span class="badge badge-project">${escapeHtml(id)}</span>`).join(' ');
}

function renderScopes(scopes) {
  if (!Array.isArray(scopes) || scopes.length === 0) return '<span class="text-muted">—</span>';
  return scopes.map(s => {
    const meta = SCOPES_BY_ID[s];
    const title = meta ? ` title="${escapeAttr(meta.label)}"` : '';
    return `<span class="badge badge-scope"${title}>${escapeHtml(s)}</span>`;
  }).join(' ');
}

function renderAllowedIps(ips) {
  if (!Array.isArray(ips) || ips.length === 0) return '<span class="text-muted">Any</span>';
  return ips.map(ip => `<span class="badge badge-project">${escapeHtml(ip)}</span>`).join(' ');
}

function renderStatus(status) {
  const map = {
    active:  '<span class="status-badge status-active">Active</span>',
    revoked: '<span class="status-badge status-revoked">Revoked</span>',
    expired: '<span class="status-badge status-expired">Expired</span>',
  };
  return map[status] || `<span class="status-badge">${escapeHtml(status ?? 'unknown')}</span>`;
}

function formatDate(iso) {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return String(iso ?? '');
  return d.toLocaleDateString('en-GB', { year: 'numeric', month: 'short', day: 'numeric' });
}

function computePreset(scopes) {
  const set = new Set(scopes);
  if (set.size === ALL_SCOPES.length && ALL_SCOPES.every(s => set.has(s))) return 'readwrite';
  if (set.size === READ_ONLY_SCOPES.length && READ_ONLY_SCOPES.every(s => set.has(s))) return 'readonly';
  return 'custom';
}

function applyPreset(container, preset) {
  const boxes = [...container.querySelectorAll('.scope-checkbox')];
  if (preset === 'readwrite') {
    boxes.forEach(b => { b.checked = true; });
  } else if (preset === 'readonly') {
    boxes.forEach(b => { b.checked = b.value !== 'issues:write'; });
  }
}

function setupEvents(container) {
  const overlayIds = ['modal-create-key', 'modal-show-key', 'modal-confirm-revoke', 'modal-confirm-rotate'];
  overlayIds.forEach(id => {
    const overlay = container.querySelector(`#${id}`);
    if (!overlay) return;
    overlay.addEventListener('click', e => {
      if (e.target === overlay) {
        if (id === 'modal-create-key') editingKeyId = null;
        closeModal(id);
      }
    });
  });

  container.querySelector('#btn-create-key').addEventListener('click', async () => {
    editingKeyId = null;
    await openKeyModal(container, null);
  });
  container.querySelector('#btn-close-create').addEventListener('click', () => { editingKeyId = null; closeModal('modal-create-key'); });
  container.querySelector('#btn-cancel-create').addEventListener('click', () => { editingKeyId = null; closeModal('modal-create-key'); });

  container.querySelector('#btn-submit-create').addEventListener('click', async () => {
    if (editingKeyId) {
      await submitEditKey(container, editingKeyId);
    } else {
      await submitCreateKey(container);
    }
  });

  container.querySelector('#key-scope-preset').addEventListener('change', e => {
    applyPreset(container, e.target.value);
  });

  container.querySelectorAll('.scope-checkbox').forEach(box => {
    box.addEventListener('change', () => {
      const selected = [...container.querySelectorAll('.scope-checkbox:checked')].map(c => c.value);
      const presetSelect = container.querySelector('#key-scope-preset');
      if (presetSelect) presetSelect.value = computePreset(selected);
    });
  });

  container.querySelector('#btn-close-reveal').addEventListener('click', async () => {
    closeModal('modal-show-key');
    await loadKeys(container);
  });

  container.querySelector('#btn-copy-key').addEventListener('click', () => {
    const val = container.querySelector('#key-display-value').textContent;
    const btn = container.querySelector('#btn-copy-key');
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(val).then(() => {
        btn.classList.add('copied');
        setTimeout(() => btn.classList.remove('copied'), 2000);
      }).catch(() => {});
    }
  });

  container.querySelector('#btn-cancel-revoke').addEventListener('click', () => closeModal('modal-confirm-revoke'));
  container.querySelector('#btn-confirm-revoke').addEventListener('click', async () => {
    if (!revokeTargetId) return;
    const errEl = container.querySelector('#revoke-key-error');
    hideError(errEl);
    try {
      const res = await fetch(`/api/system/api-keys/${encodeURIComponent(revokeTargetId)}`, {
        method: 'DELETE',
        headers: { 'X-FortenLog-Request': 'true' },
        credentials: 'include',
      });
      if (!res.ok) {
        showError(errEl, await readError(res, 'Failed to revoke key.'));
        return;
      }
      closeModal('modal-confirm-revoke');
      revokeTargetId = null;
      await loadKeys(container);
    } catch {
      showError(errEl, 'Network error. Please try again.');
    }
  });

  container.querySelector('#btn-cancel-rotate').addEventListener('click', () => closeModal('modal-confirm-rotate'));
  container.querySelector('#btn-confirm-rotate').addEventListener('click', async () => {
    if (!rotateTargetId) return;
    const errEl = container.querySelector('#rotate-key-error');
    hideError(errEl);
    const btn = container.querySelector('#btn-confirm-rotate');
    btn.disabled = true;
    btn.textContent = 'Rotating...';
    try {
      const res = await fetch(`/api/system/api-keys/${encodeURIComponent(rotateTargetId)}/rotate`, {
        method: 'POST',
        headers: { 'X-FortenLog-Request': 'true' },
        credentials: 'include',
      });
      if (!res.ok) {
        showError(errEl, await readError(res, 'Failed to rotate key.'));
        return;
      }
      const data = await res.json();
      const rawKey = data.key || data.token || data.raw_key;
      if (!rawKey) {
        showError(errEl, 'Key was rotated but no raw key was returned.');
        return;
      }
      closeModal('modal-confirm-rotate');
      await loadKeys(container);
      const rotated = keysCache.find(k => k.id === rotateTargetId);
      showKeyReveal(container, rawKey, {
        title: 'Rotated API Key',
        warning: 'This new key will never be shown again, and the old token is now invalid. Copy and store it securely now.',
        key: rotated,
      });
    } catch {
      showError(errEl, 'Network error. Please try again.');
    } finally {
      btn.disabled = false;
      btn.textContent = 'Rotate Key';
    }
  });

  container.querySelector('#api-keys-list').addEventListener('click', async e => {
    const btn = e.target.closest('button[data-action]');
    if (!btn) return;
    const action = btn.dataset.action;
    const keyId = btn.dataset.keyId;
    if (!keyId) return;
    const key = keysCache.find(k => k.id === keyId);
    if (!key) return;

    if (action === 'revoke') {
      revokeTargetId = keyId;
      hideError(container.querySelector('#revoke-key-error'));
      container.querySelector('#revoke-key-name').textContent = key.name || keyId;
      openModal('modal-confirm-revoke');
    } else if (action === 'rotate') {
      rotateTargetId = keyId;
      hideError(container.querySelector('#rotate-key-error'));
      container.querySelector('#rotate-key-name').textContent = key.name || keyId;
      openModal('modal-confirm-rotate');
    } else if (action === 'edit') {
      editingKeyId = keyId;
      await openKeyModal(container, key);
    }
  });
}

async function openKeyModal(container, key) {
  const isEdit = Boolean(key);
  container.querySelector('#key-modal-title').textContent = isEdit ? 'Edit API Key' : 'Create API Key';
  container.querySelector('#btn-submit-create').textContent = isEdit ? 'Save Changes' : 'Create Key';

  const nameInput = container.querySelector('#key-name');
  const descInput = container.querySelector('#key-description');
  const ipsInput = container.querySelector('#key-ips');
  const presetSelect = container.querySelector('#key-scope-preset');
  const expirySelect = container.querySelector('#key-expiry');
  const errEl = container.querySelector('#create-key-error');

  hideError(errEl);
  nameInput.value = isEdit ? (key.name || '') : '';
  descInput.value = isEdit ? (key.description || '') : '';
  ipsInput.value = isEdit && Array.isArray(key.allowed_ips) ? key.allowed_ips.join('\n') : '';

  // Rebuild expiry options (edit mode offers "Keep current expiry").
  let expiryOptions = '<option value="">Permanent (never expires)</option>' +
    '<option value="30">30 days</option>' +
    '<option value="90">90 days</option>' +
    '<option value="180">180 days</option>' +
    '<option value="365">365 days</option>';
  if (isEdit && key.expires_at) {
    expiryOptions = `<option value="keep">Keep current expiry (${escapeHtml(formatDate(key.expires_at))})</option>` + expiryOptions;
  }
  expirySelect.innerHTML = expiryOptions;
  expirySelect.value = (isEdit && key.expires_at) ? 'keep' : '';

  await loadProjects(container, isEdit && Array.isArray(key.project_ids) ? key.project_ids : []);

  const scopes = isEdit && Array.isArray(key.scopes) ? key.scopes : READ_ONLY_SCOPES;
  container.querySelectorAll('.scope-checkbox').forEach(box => {
    box.checked = scopes.includes(box.value);
  });
  const preset = isEdit ? computePreset(scopes) : 'readonly';
  presetSelect.value = preset;
  if (!isEdit) applyPreset(container, preset);

  openModal('modal-create-key');
  nameInput.focus();
}

async function loadProjects(container, selectedIds = []) {
  const wrap = container.querySelector('#project-checkboxes');
  wrap.innerHTML = '<div class="loading-spinner-wrap"><div class="spinner spinner-sm"></div></div>';
  const selected = new Set((selectedIds || []).map(String));
  const allSelected = selected.has('*');
  try {
    const res = await fetch('/api/settings/projects', {
      headers: { 'X-FortenLog-Request': 'true' },
      credentials: 'include',
    });
    if (!res.ok) throw new Error(String(res.status));
    const projects = await res.json();
    const list = Array.isArray(projects) ? projects : (projects.projects || []);
    wrap.innerHTML = list.map(p => {
      const id = String(p.id ?? '');
      const checked = (allSelected || selected.has(id)) ? ' checked' : '';
      return `
        <label class="project-check-item" for="proj-${escapeAttr(id)}">
          <input type="checkbox" id="proj-${escapeAttr(id)}" value="${escapeAttr(id)}" class="proj-checkbox"${checked}>
          <span class="proj-check-name">${escapeHtml(p.name ?? id)}</span>
          <span class="proj-check-id text-muted">${escapeHtml(id)}</span>
        </label>
      `;
    }).join('') || '<p class="text-muted">No projects found.</p>';
  } catch {
    wrap.innerHTML = '<p class="form-error">Failed to load projects.</p>';
  }
}

function collectAllowedIps(raw) {
  return raw.split('\n').map(s => s.trim()).filter(Boolean);
}

function validateAllowedIps(ips) {
  for (const entry of ips) {
    // Permissive IP/CIDR shape check; the backend performs full validation.
    if (!/^[0-9a-fA-F:.]+(\/\d{1,3})?$/.test(entry)) {
      return `Invalid IP/CIDR entry: ${entry}`;
    }
    if (entry.includes('/')) {
      const prefix = Number(entry.split('/')[1]);
      if (!Number.isInteger(prefix) || prefix < 0 || prefix > 128) {
        return `Invalid CIDR prefix: ${entry}`;
      }
    }
  }
  return null;
}

function getScopeValues(container) {
  return [...container.querySelectorAll('.scope-checkbox:checked')].map(c => c.value);
}

function getProjectValues(container) {
  return [...container.querySelectorAll('.proj-checkbox:checked')].map(c => c.value);
}

async function submitCreateKey(container) {
  const name = container.querySelector('#key-name').value.trim();
  const description = container.querySelector('#key-description').value.trim();
  const projectIds = getProjectValues(container);
  const scopes = getScopeValues(container);
  const expiryDays = container.querySelector('#key-expiry').value;
  const allowedIps = collectAllowedIps(container.querySelector('#key-ips').value);
  const errEl = container.querySelector('#create-key-error');
  hideError(errEl);

  if (!name) { showError(errEl, 'Name is required.'); return; }
  if (!projectIds.length) { showError(errEl, 'Select at least one project.'); return; }
  if (!scopes.length) { showError(errEl, 'Select at least one scope.'); return; }
  const ipError = validateAllowedIps(allowedIps);
  if (ipError) { showError(errEl, ipError); return; }
  if (expiryDays && (!Number.isFinite(Number(expiryDays)) || Number(expiryDays) < 1)) {
    showError(errEl, 'Expiry must be a positive number of days.'); return;
  }

  const body = {
    name,
    project_ids: projectIds,
    scopes,
    expires_in_days: expiryDays ? parseInt(expiryDays, 10) : null,
  };
  if (description) body.description = description;
  if (allowedIps.length > 0) body.allowed_ips = allowedIps;

  const btn = container.querySelector('#btn-submit-create');
  btn.disabled = true;
  btn.textContent = 'Creating...';

  try {
    const res = await fetch('/api/system/api-keys', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-FortenLog-Request': 'true',
      },
      credentials: 'include',
      body: JSON.stringify(body),
    });

    if (!res.ok) {
      const msg = res.status === 422
        ? await readError(res, 'Invalid input — check name, scopes, IPs, and expiry.')
        : await readError(res, `Error ${res.status}`);
      showError(errEl, msg);
      return;
    }

    const data = await res.json();
    const rawKey = data.key || data.token || data.raw_key;
    if (!rawKey) {
      showError(errEl, 'Key was created but no raw key was returned.');
      return;
    }
    closeModal('modal-create-key');
    await loadKeys(container);
    const created = keysCache.find(k => k.id === data.id) || data;
    showKeyReveal(container, rawKey, {
      title: 'Your New API Key',
      warning: 'This key will never be shown again. Copy and store it securely now.',
      key: created,
    });
  } catch {
    showError(errEl, 'Network error. Please try again.');
  } finally {
    btn.disabled = false;
    btn.textContent = 'Create Key';
  }
}

async function submitEditKey(container, keyId) {
  const name = container.querySelector('#key-name').value.trim();
  const description = container.querySelector('#key-description').value.trim();
  const projectIds = getProjectValues(container);
  const scopes = getScopeValues(container);
  const expiryValue = container.querySelector('#key-expiry').value;
  const allowedIps = collectAllowedIps(container.querySelector('#key-ips').value);
  const errEl = container.querySelector('#create-key-error');
  hideError(errEl);

  if (!name) { showError(errEl, 'Name is required.'); return; }
  if (!projectIds.length) { showError(errEl, 'Select at least one project.'); return; }
  if (!scopes.length) { showError(errEl, 'Select at least one scope.'); return; }
  const ipError = validateAllowedIps(allowedIps);
  if (ipError) { showError(errEl, ipError); return; }
  if (expiryValue && expiryValue !== 'keep' && (!Number.isFinite(Number(expiryValue)) || Number(expiryValue) < 1)) {
    showError(errEl, 'Expiry must be a positive number of days.'); return;
  }

  const body = {
    name,
    description,
    project_ids: projectIds,
    scopes,
    allowed_ips: allowedIps,
  };
  if (expiryValue === '') {
    // null clears any existing expiry (permanent).
    body.expires_in_days = null;
    body.permanent = true;
  } else if (expiryValue !== 'keep') {
    const days = parseInt(expiryValue, 10);
    body.expires_in_days = days;
    // Backend accepts an RFC3339 expiry timestamp on update; include it as
    // well so expiry works with both expires_in_days- and expires_at-based APIs.
    body.expires_at = new Date(Date.now() + days * 86400000).toISOString();
  }

  const btn = container.querySelector('#btn-submit-create');
  btn.disabled = true;
  btn.textContent = 'Saving...';

  try {
    const res = await fetch(`/api/system/api-keys/${encodeURIComponent(keyId)}`, {
      method: 'PUT',
      headers: {
        'Content-Type': 'application/json',
        'X-FortenLog-Request': 'true',
      },
      credentials: 'include',
      body: JSON.stringify(body),
    });

    if (!res.ok) {
      const msg = res.status === 422
        ? await readError(res, 'Invalid input — check name, scopes, IPs, and expiry.')
        : await readError(res, `Error ${res.status}`);
      showError(errEl, msg);
      return;
    }

    closeModal('modal-create-key');
    editingKeyId = null;
    await loadKeys(container);
  } catch {
    showError(errEl, 'Network error. Please try again.');
  } finally {
    btn.disabled = false;
    btn.textContent = 'Save Changes';
  }
}

function showKeyReveal(container, rawKey, { title, warning, key }) {
  container.querySelector('#show-key-title').textContent = title;
  container.querySelector('#key-reveal-warning').textContent = warning;
  container.querySelector('#key-display-value').textContent = rawKey;

  const extra = container.querySelector('#key-reveal-extra');
  const notes = [];
  const scopes = key && Array.isArray(key.scopes) ? key.scopes : null;
  if (scopes && scopes.includes('issues:write')) {
    notes.push('This key has write access and can modify issue state.');
  }
  if (!key || !key.expires_at) {
    notes.push('This key is permanent and will not expire automatically — revoke it when no longer needed.');
  }
  extra.textContent = notes.join(' ');
  openModal('modal-show-key');
}

async function readError(res, fallback) {
  try {
    const data = await res.json();
    return data.error || data.message || fallback;
  } catch {
    return fallback;
  }
}

function showError(el, msg) {
  if (!el) return;
  el.textContent = msg;
  el.style.display = 'block';
}

function hideError(el) {
  if (!el) return;
  el.textContent = '';
  el.style.display = 'none';
}

function openModal(id) {
  const el = document.getElementById(id);
  if (!el) return;
  el.style.display = 'flex';
  document.body.style.overflow = 'hidden';
}

function closeModal(id) {
  const el = document.getElementById(id);
  if (!el) return;
  el.style.display = 'none';
  if (!document.querySelector('.modal-overlay[style*="display: flex"]')) {
    document.body.style.overflow = '';
  }
}
