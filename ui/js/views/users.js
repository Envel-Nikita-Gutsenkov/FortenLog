import { api, refreshData } from '../api.js';
import { store } from '../store.js';
import { escapeHtml, escapeAttr, generatePassword } from '../utils.js';

function wirePasswordGenerator(content, inputId, buttonId) {
    const input = content.querySelector(`#${inputId}`);
    const btn = content.querySelector(`#${buttonId}`);
    if (!input || !btn) return;
    btn.addEventListener('click', () => {
        input.value = generatePassword(20);
        // Reveal the generated value so the admin can copy it and hand it over.
        input.type = 'text';
        input.focus();
        input.select();
    });
}

export async function renderUsers(container) {
    container.innerHTML = `
        <div class="view-content-inner">
            <div class="header-section" style="display: flex; justify-content: space-between; align-items: flex-end;">
                <div>
                    <h1>User Registry</h1>
                    <p>Manage access levels and platform permissions for your team.</p>
                </div>
                <button class="btn btn-primary" id="btn-invite-user">+ Add User</button>
            </div>
            <div id="users-list-container" style="display: flex; flex-direction: column; gap: 12px;">
                <div class="spinner"></div>
            </div>
        </div>`;

    const list = container.querySelector('#users-list-container');
    const inviteBtn = container.querySelector('#btn-invite-user');
    if (inviteBtn) inviteBtn.onclick = () => window.inviteUser();

    list.addEventListener('change', (e) => {
        const sel = e.target.closest('.user-role-select');
        if (!sel) return;
        window.updateUserRole(sel.getAttribute('data-username'), sel.value);
    });

    list.addEventListener('click', (e) => {
        const btn = e.target.closest('[data-user-action]');
        if (!btn) return;
        const username = btn.getAttribute('data-username') || '';
        const action = btn.getAttribute('data-user-action');
        if (action === 'projects') {
            window.manageUserProjects(username, btn.getAttribute('data-allowed-projects') || '');
        } else if (action === 'reset') {
            window.resetUserPassword(username);
        } else if (action === 'delete') {
            window.deleteUser(username);
        }
    });

    const { status, data: users, error } = await api('/api/users');
    if (status < 200 || status >= 300) {
        list.innerHTML = `<div class="no-data">Failed to load users: ${escapeHtml(error || 'request failed')}</div>`;
        return;
    }
    const currentUsername = store.currentUser && store.currentUser.username;
    list.innerHTML = (Array.isArray(users) ? users : []).map(u => {
        const projectsBtn = u.role !== 'admin'
            ? `<button class="btn btn-sm" style="padding: 8px 16px; min-width: 85px;" data-user-action="projects" data-username="${escapeAttr(u.username)}" data-allowed-projects="${escapeAttr(u.allowed_projects || '')}">Projects</button>`
            : '<div style="width: 85px;"></div>';
        return `
        <div class="user-row-card" style="display: flex; align-items: center; padding: 20px 32px; gap: 24px; margin-bottom: 0;">
            <div class="user-info" style="display: flex; align-items: center; gap: 16px; flex: 1; min-width: 200px;">
                <div class="user-avatar">${escapeHtml(String(u.username || '').substring(0, 2).toUpperCase())}</div>
                <div>
                    <div class="font-bold text-accent" style="font-size: 16px;">${escapeHtml(u.username)}</div>
                    <div class="text-secondary" style="font-size: 12px;">Created on ${new Date(u.created_at || Date.now()).toLocaleDateString()}</div>
                </div>
            </div>
            <div style="width: 150px; flex-shrink: 0;">
                <div class="text-secondary" style="font-size: 10px; font-weight: 800; margin-bottom: 6px; letter-spacing: 0.1em;">ROLE <span class="tooltip" data-tooltip="Privilege level: Admin has full control, Member has read-only access.">?</span></div>
                <select class="btn btn-sm user-role-select" data-username="${escapeAttr(u.username)}" ${u.username === currentUsername ? 'disabled' : ''} style="height: 32px; padding: 0 8px; width: 120px;">
                    <option value="user" ${u.role !== 'admin' ? 'selected' : ''}>MEMBER</option>
                    <option value="admin" ${u.role === 'admin' ? 'selected' : ''}>ADMIN</option>
                </select>
            </div>
            <div style="width: 100px; flex-shrink: 0;">
                <div class="text-secondary" style="font-size: 10px; font-weight: 800; margin-bottom: 6px; letter-spacing: 0.1em;">STATUS</div>
                <div style="color: var(--success); font-weight: 800; font-size: 12px; display: flex; align-items: center; gap: 6px;">
                    <span style="width: 8px; height: 8px; border-radius: 50%; background: var(--success); display: inline-block;"></span>
                    ACTIVE
                </div>
            </div>
            <div style="width: 290px; flex-shrink: 0; display: flex; gap: 8px; justify-content: flex-end;">
                ${projectsBtn}
                <button class="btn btn-sm" style="padding: 8px 16px;" data-user-action="reset" data-username="${escapeAttr(u.username)}">Reset Pwd</button>
                <button class="btn btn-sm btn-danger" style="padding: 8px 16px;" data-user-action="delete" data-username="${escapeAttr(u.username)}" ${u.username === currentUsername ? 'disabled' : ''}>Revoke</button>
            </div>
        </div>`;
    }).join('') || '<div class="no-data">No users found.</div>';
}

window.manageUserProjects = async (username, allowedProjectsStr) => {
    const projectsRes = await api('/api/settings/projects');
    if (projectsRes.status !== 200 || !Array.isArray(projectsRes.data)) {
        alert(`Failed to load projects${projectsRes.error ? `: ${projectsRes.error}` : ''}`);
        return;
    }
    const projects = projectsRes.data;
    const allowedList = allowedProjectsStr ? allowedProjectsStr.split(',').map(s => s.trim()) : [];
    
    const checkboxesHtml = projects.map(p => {
        const isChecked = allowedList.includes(p.id) ? 'checked' : '';
        return `
            <div style="display: flex; align-items: center; gap: 10px; margin-bottom: 12px; padding: 10px; background: var(--bg-sub); border: 1px solid var(--border); border-radius: 8px;">
                <input type="checkbox" id="proj-check-${escapeAttr(p.id)}" data-id="${escapeAttr(p.id)}" ${isChecked} style="width: 18px; height: 18px; cursor: pointer;">
                <label for="proj-check-${escapeAttr(p.id)}" style="font-size: 14px; font-weight: 700; cursor: pointer; flex: 1; text-align: left;">
                    ${escapeHtml(p.name)} <span class="text-secondary" style="font-size: 12px; font-weight: 400;">(${escapeHtml(p.id)})</span>
                </label>
            </div>
        `;
    }).join('') || '<div class="text-secondary">No projects registered. Create projects in the Project Registry first.</div>';
    
    window.dispatchEvent(new CustomEvent('open-modal', {
        detail: {
            title: `Manage Project Access: ${username}`,
            html: `
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <p class="text-secondary" style="font-size: 13px; text-align: left;">Select the specific projects that <b>${escapeHtml(username)}</b> is authorized to access and view telemetry for.</p>
                    <div style="max-height: 250px; overflow-y: auto; padding-right: 4px;">
                        ${checkboxesHtml}
                    </div>
                    <div style="display: flex; gap: 12px; margin-top: 24px;">
                        <button class="btn btn-primary" id="btn-save-user-projects" style="flex: 1; height: 44px;">Save Access</button>
                        <button class="btn" data-action="close-modal" style="flex: 1; height: 44px;">Cancel</button>
                    </div>
                </div>
            `,
            onRender: (content) => {
                content.querySelector('#btn-save-user-projects').onclick = async () => {
                    const selected = [];
                    content.querySelectorAll('input[type="checkbox"]:checked').forEach(cb => {
                        selected.push(cb.getAttribute('data-id'));
                    });
                    
                    const allowed_projects = selected.join(',');
                    
                    const res = await api(`/api/users/${encodeURIComponent(username)}/projects`, {
                        method: 'PUT',
                        body: JSON.stringify({ allowed_projects })
                    });
                    
                    if (res.status === 200) {
                        alert('Project access permissions updated successfully.');
                        window.closeModal();
                        await refreshData();
                        const view = document.getElementById('view-content');
                        if (view) await renderUsers(view);
                    } else {
                        alert('Failed to update project access: ' + (res.error || 'request failed'));
                    }
                };
            }
        }
    }));
};

window.inviteUser = () => {
    window.dispatchEvent(new CustomEvent('open-modal', {
        detail: {
            title: 'Create New User Account',
            html: `
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <p class="text-secondary" style="font-size: 13px;">Create a new administrative or member identity for your team. Initial passwords should be changed by the user upon first login.</p>
                    <div>
                        <label class="text-secondary font-bold" style="font-size: 11px; display: block; margin-bottom: 6px;">USERNAME</label>
                        <input type="text" id="add-username" class="search-input" style="width: 100%;" placeholder="username">
                    </div>
                    <div>
                        <label class="text-secondary font-bold" style="font-size: 11px; display: block; margin-bottom: 6px;">INITIAL PASSWORD</label>
                        <div class="pwd-field">
                            <input type="password" id="add-password" class="search-input" placeholder="At least 12 chars with upper, lower, digit and symbol">
                            <button type="button" class="btn pwd-gen-btn" id="btn-gen-password" title="Generate a strong random password">Generate</button>
                        </div>
                    </div>
                    <div style="display: flex; align-items: center; gap: 10px; margin-top: 8px;">
                        <input type="checkbox" id="add-is-admin" style="width: 18px; height: 18px; cursor: pointer;">
                        <label for="add-is-admin" style="font-size: 14px; font-weight: 700; cursor: pointer;">Grant Administrative Privileges</label>
                    </div>
                    <div style="display: flex; gap: 12px; margin-top: 24px;">
                        <button class="btn btn-primary" id="btn-create-user" style="flex: 1; height: 44px;">Create Identity</button>
                        <button class="btn" data-action="close-modal" style="flex: 1; height: 44px;">Cancel</button>
                    </div>
                </div>
            `,
            onRender: (content) => {
                wirePasswordGenerator(content, 'add-password', 'btn-gen-password');
                content.querySelector('#btn-create-user').onclick = async () => {
                    const username = content.querySelector('#add-username').value;
                    const password = content.querySelector('#add-password').value;
                    const is_admin = content.querySelector('#add-is-admin').checked;
                    if (!username || !password) return alert('Username and password are required.');
                    
                    const res = await api('/api/users', {
                        method: 'POST',
                        body: JSON.stringify({ username, password, is_admin, role: is_admin ? 'admin' : 'user' })
                    });
                    
                    if (res.status === 200 || res.status === 201) {
                        alert('User created successfully.');
                        window.closeModal();
                        await refreshData();
                        const view = document.getElementById('view-content');
                        if (view) await renderUsers(view);
                    } else {
                        alert(`Failed to create user: ${res.error || 'User might already exist or password policy not met.'}`);
                    }
                };
            }
        }
    }));
};

window.deleteUser = async (username) => {
    if (confirm(`Revoke access for ${username}?`)) {
        const res = await api(`/api/users/${encodeURIComponent(username)}`, { method: 'DELETE' });
        if (res.status < 200 || res.status >= 300) {
            alert(`Failed to revoke user ${username}: ` + (res.error || 'request failed'));
            return;
        }
        await refreshData();
        const view = document.getElementById('view-content');
        if (view) await renderUsers(view);
    }
};

window.resetUserPassword = async (username) => {
    window.dispatchEvent(new CustomEvent('open-modal', {
        detail: {
            title: `Reset Password: ${username}`,
            html: `
                <div style="display: flex; flex-direction: column; gap: 16px;">
                    <p class="text-secondary" style="font-size: 13px; margin: 0;">Set a new password for <b>${escapeHtml(username)}</b>. The user will be required to change it on next login. Password must be at least 12 characters and contain uppercase, lowercase, digits and a special character.</p>
                    <div class="pwd-field">
                        <input type="password" id="reset-user-password" class="search-input" placeholder="New password">
                        <button type="button" class="btn pwd-gen-btn" id="btn-gen-reset-password" title="Generate a strong random password">Generate</button>
                    </div>
                    <div style="display: flex; gap: 12px; margin-top: 8px;">
                        <button class="btn btn-primary" id="btn-confirm-reset-password" style="flex: 1; height: 44px;">Reset Password</button>
                        <button class="btn" data-action="close-modal" style="flex: 1; height: 44px;">Cancel</button>
                    </div>
                </div>
            `,
            onRender: (content) => {
                wirePasswordGenerator(content, 'reset-user-password', 'btn-gen-reset-password');
                content.querySelector('#btn-confirm-reset-password').onclick = async () => {
                    const newPwd = content.querySelector('#reset-user-password').value;
                    if (!newPwd) {
                        alert('New password is required.');
                        return;
                    }
                    const res = await api(`/api/users/${encodeURIComponent(username)}/reset-password`, { method: 'POST', body: JSON.stringify({ new_password: newPwd }) });
                    if (res.status === 200) {
                        alert('Password reset successful.');
                        window.closeModal();
                    } else {
                        alert(`Failed to reset password: ${res.error || 'Unknown error.'}`);
                    }
                };
            }
        }
    }));
};

window.updateUserRole = async (username, role) => {
    const res = await api(`/api/users/${encodeURIComponent(username)}/role`, { method: 'PUT', body: JSON.stringify({ role }) });
    if (res.status < 200 || res.status >= 300) {
        alert(`Failed to update role for ${username}: ` + (res.error || 'request failed'));
        const view = document.getElementById('view-content');
        if (view) await renderUsers(view);
        return;
    }
    alert(`Role updated to ${role}.`);
    await refreshData();
};
