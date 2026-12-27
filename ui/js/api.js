import { store, updateStore } from './store.js';

export async function api(url, options = {}) {
    try {
        const res = await fetch(url, {
            ...options,
            credentials: 'same-origin',
            headers: {
                'Content-Type': 'application/json',
                'X-FortenLog-Request': 'true',
                ...options.headers
            },
        });
        const parseBody = (text) => {
            if (!text) return null;
            try { return JSON.parse(text); } catch { return text; }
        };
        const looksLikeHtml = (text) => /^\s*</.test(text) || /<html[\s>]/i.test(text) || /<!doctype/i.test(text);
        const friendlyError = (status) => {
            if (status === 504) return 'Gateway timeout (504): the request took longer than the reverse proxy allows. Increase proxy_read_timeout for /api/ai/ in nginx, or stop the request and retry.';
            if (status === 502) return 'Bad gateway (502): the server or AI provider did not respond in time.';
            if (status === 503) return 'Service unavailable (503). Try again shortly.';
            return `Server returned an HTML error page (HTTP ${status})`;
        };
        if (!res.ok) {
            const text = await res.text();
            const parsed = parseBody(text);
            const isHtml = typeof parsed === 'string' && looksLikeHtml(parsed);
            const objectError = parsed && typeof parsed === 'object' && (parsed.error || parsed.message);
            let error;
            if (objectError) {
                error = objectError;
            } else if (isHtml || res.status === 502 || res.status === 503 || res.status === 504) {
                // Never surface raw reverse-proxy HTML pages as the error text.
                error = friendlyError(res.status);
            } else if (typeof parsed === 'string' && parsed.trim()) {
                error = parsed.length > 500 ? `${parsed.slice(0, 500)}…` : parsed;
            } else {
                error = 'Request failed';
            }
            if (res.status === 401 && !url.includes('/api/system/login') && !url.includes('/api/system/me')) {
                localStorage.removeItem('logged_in');
                window.location.reload();
            }
            return { status: res.status, data: isHtml ? null : parsed, error };
        }
        const text = await res.text();
        return {
            status: res.status,
            data: parseBody(text) ?? {}
        };
    } catch (e) {
        console.warn(`API Failed: ${url}`, e);
        return { status: 0, data: null, error: e.message };
    }
}

export async function refreshData() {
    // 1. Fetch user profile if not cached yet
    if (!store.currentUser) {
        const meRes = await api('/api/system/me');
        if (meRes.data && meRes.data.username) {
            store.currentUser = meRes.data;
            if (meRes.data.password_change_required) {
                localStorage.setItem('password_change_required', 'true');
            } else {
                localStorage.removeItem('password_change_required');
            }
        }
    }

    // 2. Fetch projects first
    const projectsRes = await api('/api/settings/projects');
    const projects = projectsRes.data || [];

    // 3. Determine active projectId based on permissions
    let projectId = store.currentProjectId || 'all';
    if (store.currentUser && !store.currentUser.is_admin) {
        if (projectId === 'all' || !projects.some(p => p.id === projectId)) {
            projectId = projects.length > 0 ? projects[0].id : 'none';
            store.currentProjectId = projectId;
        }
    }

    // 4. Fetch the rest of the data
    const [statsRes, monitorsRes, storageRes, auditRes, settingsRes] = await Promise.all([
        projectId !== 'none' ? api(`/api/dashboard/stats?project_id=${projectId}`) : Promise.resolve({ data: { issues: [] } }),
        projectId !== 'none' ? api(`/api/uptime?project_id=${projectId}`) : Promise.resolve({ data: [] }),
        store.currentUser && store.currentUser.is_admin ? api('/api/settings/storage') : Promise.resolve({ data: null }),
        store.currentUser && store.currentUser.is_admin ? api('/api/settings/audit') : Promise.resolve({ data: [] }),
        store.currentUser && store.currentUser.is_admin ? api('/api/system/settings') : Promise.resolve({ data: {} })
    ]);

    updateStore({
        stats: statsRes.data || { issues: [] },
        monitors: monitorsRes.data || [],
        storage: storageRes.data || null,
        projects: projects,
        auditLogs: auditRes.data || [],
        systemSettings: settingsRes.data || {}
    });
}

export async function resolveIssue(id) {
    const issue = (store.stats.issues || []).find(i => i.id === id);
    const projectId = issue ? issue.project_id : (store.currentProjectId || 'all');
    return api(`/api/projects/${encodeURIComponent(projectId)}/issues/${encodeURIComponent(id)}/resolve`, { method: 'POST' });
}

export async function deleteProject(id) {
    const res = await api(`/api/settings/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
    if (res.status >= 200 && res.status < 300) {
        await refreshData();
        return { success: true, status: res.status };
    }
    return { success: false, status: res.status, error: res.error };
}

export async function createProject(payload) {
    const res = await api('/api/settings/projects', {
        method: 'POST',
        body: JSON.stringify(payload)
    });
    if (res.status === 200) {
        await refreshData();
        return { success: true };
    }
    return { success: false, status: res.status, error: res.error };
}
