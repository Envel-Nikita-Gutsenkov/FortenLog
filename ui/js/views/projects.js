import { store } from '../store.js';
import { api, refreshData, deleteProject, createProject } from '../api.js';
import { escapeHtml, escapeAttr } from '../utils.js';

export function renderProjects(container) {
    const isAdmin = !!(store.currentUser && store.currentUser.is_admin);
    container.innerHTML = `
        <div style="padding: 24px;">
            <div style="display: flex; justify-content: space-between; align-items: center; margin-bottom: 24px;">
                <h1>Project Registry</h1>
                ${isAdmin ? '<button class="btn btn-primary" id="btn-create-project">Create Project</button>' : ''}
            </div>
            <div class="dashboard-grid">
                ${(store.projects || []).map(p => `
                    <div class="card" style="${p.id === store.currentProjectId ? 'border-color: var(--accent);' : ''}">
                        <div style="display: flex; justify-content: space-between; align-items: flex-start;">
                            <div>
                                <div style="font-weight: 800; font-size: 16px;">${escapeHtml(p.name)}</div>
                                <div style="font-size: 11px; color: var(--text-secondary); margin-top: 4px;">ID: ${escapeHtml(p.id)}</div>
                            </div>
                            <div style="display: flex; gap: 8px;">
                                <button class="btn btn-sm ${p.id === store.currentProjectId ? 'btn-primary' : ''}" data-action="select" data-id="${escapeAttr(p.id)}">
                                    ${p.id === store.currentProjectId ? 'Active' : 'Select'}
                                </button>
                                ${isAdmin ? `<button class="btn btn-sm" data-action="settings" data-id="${escapeAttr(p.id)}">Settings</button>
                                <button class="btn btn-sm btn-danger" data-action="delete" data-id="${escapeAttr(p.id)}">Delete</button>` : ''}
                            </div>
                        </div>
                        <div style="margin-top: 16px; padding: 12px; background: var(--bg-sub); border-radius: 6px; border: 1px solid var(--border);">
                            <div style="font-size: 10px; text-transform: uppercase; color: var(--text-secondary); margin-bottom: 6px; font-weight: 800; display: flex; justify-content: space-between;">
                                 <span>Client DSN (Public)</span>
                                 <span class="copy-dsn" style="cursor: pointer; color: var(--accent);" data-key="${escapeAttr(p.api_key)}" data-id="${escapeAttr(p.id)}">Copy</span>
                            </div>
                            <code style="font-size: 11px; font-family: 'Roboto Mono', monospace; word-break: break-all; color: var(--text-primary);">${escapeHtml(`${window.location.protocol}//${p.api_key}@${window.location.host}/${p.id}`)}</code>
                        </div>
                        <div style="margin-top: 12px; display: flex; flex-direction: column; gap: 8px; font-size: 12px; font-weight: 600;">
                            <div style="display: flex; justify-content: space-between;">
                                <span>Retention:</span>
                                <b style="color: var(--text-primary);">${escapeHtml(p.retention_days ?? 14)} days</b>
                            </div>
                            <div style="display: flex; justify-content: space-between;">
                                <span>RAM Cache Limit:</span>
                                <b style="color: var(--accent);">${escapeHtml(p.cache_size_mb ?? 256)} MB</b>
                            </div>
                            <div style="display: flex; justify-content: space-between;">
                                <span>GitHub Repository:</span>
                                <b style="color: var(--text-secondary);">${escapeHtml(p.github_repo || 'Not Linked')}</b>
                            </div>
                        </div>
                    </div>
                `).join('')}
            </div>
        </div>
    `;

    const createBtn = container.querySelector('#btn-create-project');
    if (createBtn) createBtn.onclick = showCreateProjectModal;

    container.querySelectorAll('.copy-dsn').forEach(el => {
        el.addEventListener('click', () => window.copyDsn(el, el.getAttribute('data-key'), el.getAttribute('data-id')));
    });

    container.querySelectorAll('[data-action="select"]').forEach(btn => {
        btn.onclick = () => {
            const id = btn.getAttribute('data-id');
            window.switchProject(id);
            window.navigate('issues');
        };
    });

    container.querySelectorAll('[data-action="settings"]').forEach(btn => {
        btn.onclick = () => {
            const id = btn.getAttribute('data-id');
            const project = store.projects.find(p => p.id === id);
            showEditProjectModal(project);
        };
    });

    container.querySelectorAll('[data-action="delete"]').forEach(btn => {
        btn.onclick = async () => {
            const id = btn.getAttribute('data-id');
            if (confirm(`Delete project ${id}? This action is permanent.`)) {
                const result = await deleteProject(id);
                if (!result.success) {
                    alert(`Failed to delete project ${id}: ` + (result.error || 'request failed'));
                    return;
                }
                await refreshData();
            }
        };
    });
}

function showCreateProjectModal() {
    window.dispatchEvent(new CustomEvent('open-modal', { detail: {
        title: 'Create New Project',
        html: `
            <div style="display: flex; flex-direction: column; gap: 15px;">
                <input type="text" id="p-name" class="search-input" placeholder="Project Name">
                <input type="text" id="p-id" class="search-input" placeholder="Project ID (slug, auto-generated if empty)">
                <input type="text" id="p-repo" class="search-input" placeholder="GitHub Repository (org/repo, e.g. owner/repo)">
                <div style="display: flex; align-items: center; gap: 10px; justify-content: space-between;">
                    <label style="font-size: 12px; font-weight: 800; color: var(--text-secondary);">RETENTION (DAYS):</label>
                    <input type="number" id="p-retention" class="search-input" value="14" style="width: 80px;" min="1" max="365">
                </div>
                <div style="display: flex; align-items: center; gap: 10px; justify-content: space-between;">
                    <label style="font-size: 12px; font-weight: 800; color: var(--text-secondary);">RAM CACHE LIMIT (MB):</label>
                    <input type="number" id="p-cache" class="search-input" value="256" style="width: 80px;" min="16" max="4096">
                </div>
                <div style="display: flex; gap: 10px; margin-top: 10px;">
                    <button class="btn btn-primary" id="modal-submit">Create Project</button>
                    <button class="btn" id="modal-cancel">Cancel</button>
                </div>
            </div>
        `,
        onRender: (content) => {
            content.querySelector('#modal-cancel').onclick = () => window.dispatchEvent(new CustomEvent('close-modal'));
            content.querySelector('#modal-submit').onclick = async () => {
                const name = content.querySelector('#p-name').value.trim();
                const id = content.querySelector('#p-id').value.trim();
                const repo = content.querySelector('#p-repo').value.trim();
                const retention = parseInt(content.querySelector('#p-retention').value, 10) || 14;
                const cacheSize = parseInt(content.querySelector('#p-cache').value, 10) || 256;
                if (!name) {
                    alert('Error: Project name is required.');
                    return;
                }
                if (retention < 1 || retention > 365) {
                    alert('Error: Retention must be between 1 and 365 days.');
                    return;
                }
                if (cacheSize < 16 || cacheSize > 4096) {
                    alert('Error: Cache limit must be between 16 and 4096 MB.');
                    return;
                }
                const result = await createProject({ id: id || null, name, github_repo: repo || null, retention_days: retention, cache_size_mb: cacheSize });
                if (result.success) {
                    window.dispatchEvent(new CustomEvent('close-modal'));
                    await refreshData();
                    alert('Success: Project registered successfully.');
                } else {
                    if (result.status === 409) {
                        alert('Error: A project with this ID/slug already exists. Please choose a unique ID.');
                    } else if (result.status === 403) {
                        alert('Error: Forbidden. Administrator privileges required.');
                    } else {
                        alert('Error: Failed to register project: ' + (result.error || 'verify project fields and system diagnostics'));
                    }
                }
            };
        }
    }}));
}

function showEditProjectModal(project) {
    window.dispatchEvent(new CustomEvent('open-modal', { detail: {
        title: `Project Settings: ${project.name || project.id}`,
        html: `
            <div style="display: flex; flex-direction: column; gap: 15px;">
                <div>
                    <label class="highlight-label">Display Name</label>
                    <input type="text" id="p-name" class="search-input" value="${escapeAttr(project.name)}" style="width: 100%">
                </div>
                <div>
                    <label class="highlight-label">GitHub Repository (org/repo)</label>
                    <input type="text" id="p-repo" class="search-input" value="${escapeAttr(project.github_repo || '')}" placeholder="owner/repo" style="width: 100%">
                </div>
                <div style="display: flex; align-items: center; gap: 10px; justify-content: space-between;">
                    <label style="font-size: 12px; font-weight: 800; color: var(--text-secondary);">RETENTION (DAYS):</label>
                    <input type="number" id="p-retention" class="search-input" value="${escapeAttr(project.retention_days ?? 14)}" style="width: 80px;" min="1" max="365">
                </div>
                <div style="display: flex; align-items: center; gap: 10px; justify-content: space-between;">
                    <label style="font-size: 12px; font-weight: 800; color: var(--text-secondary);">RAM CACHE LIMIT (MB):</label>
                    <input type="number" id="p-cache" class="search-input" value="${escapeAttr(project.cache_size_mb ?? 256)}" style="width: 80px;" min="16" max="4096">
                </div>
                <div style="display: flex; gap: 10px; margin-top: 10px;">
                    <button class="btn btn-primary" id="modal-submit">Save Changes</button>
                    <button class="btn" id="modal-cancel">Cancel</button>
                </div>
            </div>
        `,
        onRender: (content) => {
            content.querySelector('#modal-cancel').onclick = () => window.dispatchEvent(new CustomEvent('close-modal'));
            content.querySelector('#modal-submit').onclick = async () => {
                const name = content.querySelector('#p-name').value.trim();
                const repo = content.querySelector('#p-repo').value.trim();
                const retention = parseInt(content.querySelector('#p-retention').value, 10) || 14;
                const cacheSize = parseInt(content.querySelector('#p-cache').value, 10) || 256;
                if (!name) {
                    alert('Error: Project name is required.');
                    return;
                }
                if (retention < 1 || retention > 365) {
                    alert('Error: Retention must be between 1 and 365 days.');
                    return;
                }
                if (cacheSize < 16 || cacheSize > 4096) {
                    alert('Error: Cache limit must be between 16 and 4096 MB.');
                    return;
                }
                
                const res = await api(`/api/settings/projects/${encodeURIComponent(project.id)}`, {
                    method: 'PUT',
                    body: JSON.stringify({ name, github_repo: repo, retention_days: retention, cache_size_mb: cacheSize })
                });
                if (res.status < 200 || res.status >= 300) {
                    alert('Error: Failed to update project: ' + (res.error || 'request failed'));
                    return;
                }
                
                window.dispatchEvent(new CustomEvent('close-modal'));
                await refreshData();
            };
        }
    }}));
}

window.copyDsn = async (btn, api_key, id) => {
    try {
        await navigator.clipboard.writeText(`${window.location.protocol}//${api_key}@${window.location.host}/${id}`);
        const oldText = btn.innerText;
        btn.innerText = 'Copied!';
        btn.style.color = '#2ecc71';
        setTimeout(() => {
            btn.innerText = oldText;
            btn.style.color = '';
        }, 2000);
    } catch (err) {
        alert('Failed to copy. Please copy manually.');
    }
};
