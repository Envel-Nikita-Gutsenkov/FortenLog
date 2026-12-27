import { api } from '../api.js';
import { escapeHtml, escapeAttr } from '../utils.js';

export async function renderDocs(container) {
    container.innerHTML = `
        <style>
            .docs-container {
                display: flex;
                gap: 24px;
                margin-top: 20px;
                align-items: flex-start;
            }
            .docs-sidebar {
                width: 264px;
                display: flex;
                flex-direction: column;
                gap: 3px;
                flex-shrink: 0;
                position: sticky;
                top: 20px;
                max-height: calc(100vh - 100px);
                overflow-y: auto;
                overscroll-behavior: contain;
                padding-right: 4px;
            }
            .docs-sidebar::-webkit-scrollbar { width: 4px; }
            .docs-sidebar::-webkit-scrollbar-track { background: transparent; }
            .docs-sidebar::-webkit-scrollbar-thumb { background: var(--border); border-radius: 2px; }
            .docs-search-wrap { padding: 0 6px 10px; }
            .docs-search {
                width: 100%;
                box-sizing: border-box;
                padding: 9px 12px;
                border-radius: 8px;
                border: 1px solid var(--border);
                background: var(--bg-sub);
                color: var(--text);
                font-size: 12px;
                outline: none;
            }
            .docs-search:focus { border-color: var(--accent); }
            .docs-sidebar-group {
                font-size: 10px;
                font-weight: 800;
                text-transform: uppercase;
                letter-spacing: 0.1em;
                color: var(--text-secondary);
                padding: 12px 16px 4px;
                margin-top: 4px;
            }
            .docs-nav-btn {
                display: flex;
                align-items: center;
                gap: 10px;
                padding: 8px 16px;
                border-radius: 8px;
                background: transparent;
                border: 1px solid transparent;
                color: var(--text-secondary);
                font-weight: 600;
                font-size: 13px;
                text-align: left;
                cursor: pointer;
                transition: all 0.15s ease;
                width: 100%;
            }
            .docs-nav-btn:hover { background: var(--border); color: var(--text); }
            .docs-nav-btn.active {
                background: rgba(162, 122, 245, 0.12);
                border-color: rgba(162, 122, 245, 0.35);
                color: var(--accent);
            }
            .docs-content {
                flex-grow: 1;
                background: var(--bg-sub);
                border: 1px solid var(--border);
                border-radius: 16px;
                padding: 32px 38px 48px;
                min-width: 0;
                box-shadow: 0 4px 24px rgba(0, 0, 0, 0.18);
                position: relative;
            }
            .doc-section { display: none; }
            .doc-section.active {
                display: block;
                animation: docFadeIn 0.25s ease;
            }
            @keyframes docFadeIn {
                from { opacity: 0; transform: translateY(8px); }
                to   { opacity: 1; transform: translateY(0); }
            }
            .doc-section h2 {
                font-size: 24px;
                font-weight: 800;
                margin-bottom: 8px;
                color: var(--text);
                display: flex;
                align-items: center;
                gap: 12px;
                letter-spacing: -0.5px;
            }
            .doc-section .section-lead {
                font-size: 14px;
                line-height: 1.7;
                color: var(--text-secondary);
                margin-bottom: 24px;
                max-width: 720px;
            }
            .doc-section h3 {
                font-size: 16px;
                font-weight: 700;
                color: var(--text);
                margin: 32px 0 12px;
                display: flex;
                align-items: center;
                gap: 8px;
                scroll-margin-top: 20px;
            }
            .doc-section h4 {
                font-size: 13px;
                font-weight: 700;
                color: var(--text);
                margin: 20px 0 10px;
                scroll-margin-top: 20px;
            }
            .doc-section p {
                font-size: 13px;
                line-height: 1.65;
                color: var(--text-secondary);
                margin-bottom: 16px;
            }
            .doc-section ul, .doc-section ol {
                padding-left: 18px;
                margin-bottom: 16px;
            }
            .doc-section li {
                font-size: 13px;
                line-height: 1.65;
                color: var(--text-secondary);
                margin-bottom: 5px;
            }
            .doc-section li strong { color: var(--text); }
            .doc-section code {
                background: rgba(162,122,245,0.1);
                color: var(--accent);
                padding: 1px 5px;
                border-radius: 4px;
                font-family: 'Fira Code', Consolas, Monaco, monospace;
                font-size: 12px;
            }
            .doc-section pre code { background: transparent; color: inherit; padding: 0; }
            .docs-toc {
                background: rgba(255,255,255,0.02);
                border: 1px solid var(--border);
                border-radius: 10px;
                padding: 14px 18px;
                margin: 0 0 24px;
                max-width: 760px;
            }
            .docs-toc-title {
                font-size: 10px;
                font-weight: 800;
                text-transform: uppercase;
                letter-spacing: 0.1em;
                color: var(--text-secondary);
                margin-bottom: 8px;
            }
            .docs-toc a {
                display: block;
                color: var(--text-secondary);
                text-decoration: none;
                font-size: 12px;
                padding: 3px 0;
                line-height: 1.4;
                cursor: pointer;
            }
            .docs-toc a:hover { color: var(--accent); }
            .docs-toc a.toc-sub { padding-left: 14px; font-size: 11px; opacity: 0.85; }
            .docs-top-btn {
                position: fixed;
                right: 28px;
                bottom: 28px;
                width: 40px;
                height: 40px;
                border-radius: 50%;
                border: 1px solid var(--border);
                background: var(--bg-sub);
                color: var(--text);
                cursor: pointer;
                display: none;
                align-items: center;
                justify-content: center;
                font-size: 18px;
                z-index: 40;
                box-shadow: 0 4px 16px rgba(0,0,0,0.3);
            }
            .docs-top-btn.visible { display: flex; }
            .doc-divider {
                height: 1px;
                background: var(--border);
                margin: 32px 0;
            }
            .feature-tag {
                background: rgba(162, 122, 245, 0.1);
                color: var(--accent);
                padding: 2px 8px;
                border-radius: 4px;
                font-size: 10px;
                font-weight: 700;
                border: 1px solid rgba(162, 122, 245, 0.2);
                text-transform: uppercase;
                letter-spacing: 0.05em;
            }
            .tag-new {
                background: rgba(0, 184, 148, 0.1);
                color: #00b894;
                padding: 2px 8px;
                border-radius: 4px;
                font-size: 10px;
                font-weight: 700;
                border: 1px solid rgba(0, 184, 148, 0.25);
            }
            .param-table {
                width: 100%;
                border-collapse: collapse;
                margin: 16px 0 24px;
                background: rgba(255,255,255,0.02);
                border-radius: 8px;
                overflow: hidden;
            }
            .param-table th, .param-table td {
                padding: 10px 13px;
                text-align: left;
                font-size: 13px;
                border-bottom: 1px solid var(--border);
                vertical-align: top;
            }
            .param-table tr:last-child td { border-bottom: none; }
            .param-table th {
                background: rgba(255,255,255,0.04);
                font-weight: 700;
                text-transform: uppercase;
                font-size: 10px;
                letter-spacing: 0.1em;
                color: var(--text-secondary);
            }
            .param-table td code {
                background: rgba(162,122,245,0.08);
                color: var(--accent);
                padding: 2px 6px;
                border-radius: 4px;
                font-family: monospace;
                font-size: 12px;
            }
            .code-header {
                display: flex;
                justify-content: space-between;
                align-items: center;
                background: #13131e;
                border: 1px solid var(--border);
                border-bottom: none;
                padding: 9px 14px;
                border-top-left-radius: 8px;
                border-top-right-radius: 8px;
                font-size: 11px;
                font-family: monospace;
                color: var(--text-secondary);
            }
            .code-box { margin: 0 0 20px; position: relative; }
            .code-content-pre {
                margin: 0;
                padding: 16px 18px;
                background: #0a0a10;
                border: 1px solid var(--border);
                border-bottom-left-radius: 8px;
                border-bottom-right-radius: 8px;
                overflow-x: auto;
                font-family: 'Fira Code', 'Cascadia Code', Consolas, Monaco, monospace;
                font-size: 13px;
                line-height: 1.6;
                color: #e5c07b;
            }
            .copy-btn {
                background: transparent;
                border: 1px solid var(--border);
                color: var(--text-secondary);
                padding: 3px 10px;
                border-radius: 4px;
                font-size: 11px;
                cursor: pointer;
                transition: all 0.15s;
                font-family: inherit;
            }
            .copy-btn:hover { background: var(--border); color: var(--text); }
            .badge-method {
                padding: 2px 7px;
                border-radius: 4px;
                font-weight: 800;
                font-size: 10px;
                letter-spacing: 0.05em;
                font-family: monospace;
                margin-right: 4px;
            }
            .badge-method.post { background: rgba(9,132,227,0.15); color: #0984e3; }
            .badge-method.get  { background: rgba(0,184,148,0.15); color: #00b894; }
            .badge-method.patch { background: rgba(241,196,15,0.15); color: #f1c40f; }
            .badge-method.delete { background: rgba(231,76,60,0.15); color: #e74c3c; }
            .dsn-interactive-container {
                background: rgba(162,122,245,0.04);
                border: 1px dashed rgba(162,122,245,0.4);
                padding: 16px 20px;
                border-radius: 12px;
                margin-bottom: 20px;
            }
            .dsn-interactive-title {
                font-size: 13px;
                font-weight: 700;
                margin-bottom: 10px;
                color: var(--accent);
            }
            .dsn-select {
                padding: 8px 12px;
                border-radius: 6px;
                background: var(--bg-sub);
                border: 1px solid var(--border);
                color: var(--text);
                font-size: 13px;
                cursor: pointer;
                max-width: 320px;
            }
            .info-grid {
                display: grid;
                grid-template-columns: 1fr 1fr;
                gap: 16px;
                margin-bottom: 24px;
            }
            @media (max-width: 900px) {
                .docs-container { flex-direction: column; }
                .docs-sidebar { width: 100%; position: static; max-height: none; }
                .info-grid { grid-template-columns: 1fr; }
            }
            .info-panel {
                background: rgba(255,255,255,0.02);
                border: 1px solid var(--border);
                border-radius: 10px;
                padding: 18px;
            }
            .info-panel h4 {
                color: var(--text);
                font-size: 14px;
                margin-bottom: 8px;
                font-weight: 700;
            }
            .info-panel p {
                font-size: 13px;
                color: var(--text-secondary);
                line-height: 1.55;
                margin-bottom: 0;
            }
            .callout {
                padding: 14px 18px;
                border-radius: 8px;
                margin: 16px 0;
                font-size: 13px;
                line-height: 1.55;
            }
            .callout-purple {
                border-left: 3px solid var(--accent);
                background: rgba(162,122,245,0.06);
                color: var(--text-secondary);
            }
            .callout-yellow {
                border-left: 3px solid #f1c40f;
                background: rgba(241,196,15,0.05);
                color: var(--text-secondary);
            }
            .callout-green {
                border-left: 3px solid #00b894;
                background: rgba(0,184,148,0.05);
                color: var(--text-secondary);
            }
            .callout-red {
                border-left: 3px solid #e74c3c;
                background: rgba(231,76,60,0.05);
                color: var(--text-secondary);
            }
            .callout strong { color: var(--text); display: block; margin-bottom: 4px; font-size: 13px; }
            .step-list { counter-reset: step-counter; list-style: none; padding-left: 0; }
            .step-list li {
                counter-increment: step-counter;
                display: flex;
                gap: 14px;
                margin-bottom: 20px;
                font-size: 13px;
                color: var(--text-secondary);
                line-height: 1.6;
            }
            .step-list li::before {
                content: counter(step-counter);
                display: flex;
                align-items: center;
                justify-content: center;
                min-width: 26px;
                height: 26px;
                border-radius: 50%;
                background: rgba(162,122,245,0.15);
                border: 1px solid rgba(162,122,245,0.3);
                color: var(--accent);
                font-weight: 800;
                font-size: 12px;
                margin-top: 1px;
            }
            .step-list li strong { color: var(--text); }
            .ui-screen-card {
                background: rgba(255,255,255,0.02);
                border: 1px solid var(--border);
                border-radius: 10px;
                padding: 20px;
                margin-bottom: 20px;
            }
            .ui-screen-card h4 {
                display: flex;
                align-items: center;
                gap: 10px;
                color: var(--text);
                font-size: 14px;
                font-weight: 700;
                margin-bottom: 12px;
            }
            .ui-screen-card .screen-icon {
                width: 32px;
                height: 32px;
                border-radius: 8px;
                display: flex;
                align-items: center;
                justify-content: center;
                font-size: 16px;
                flex-shrink: 0;
            }
        </style>

        <div class="view-content-inner">
            <div class="header-section">
                <h1>Platform Documentation</h1>
                <p>FortenLog — self-hosted error tracking, product analytics, uptime monitoring and an AI assistant in a single Rust binary. Everything here reflects the actual behavior of this server.</p>
            </div>

            <div class="dsn-interactive-container">
                <div class="dsn-interactive-title">Your project credentials — pick a project to auto-fill code examples (<span class="active-key">[API_KEY]</span> / <span class="active-project">[PROJECT_ID]</span>)</div>
                <div style="display:flex; gap:12px; align-items:center; flex-wrap:wrap;">
                    <select id="docs-project-selector" class="dsn-select"></select>
                    <div id="docs-dsn-display" style="font-family:monospace; font-size:12px; overflow-x:auto; white-space:nowrap; flex-grow:1; min-width:0; padding:8px 10px; border:1px solid var(--border); border-radius:6px; background:var(--bg-sub); color:var(--text);"></div>
                    <button class="copy-btn" data-copy-dsn="true" style="flex-shrink:0;">Copy DSN</button>
                </div>
                <div class="dsn-hint" style="font-size:11px; color:var(--text-secondary); margin-top:8px;">Sentry SDKs require a numeric project id in the DSN; use the <code>tunnel</code> option (or a numeric project id) as described in the integration guides below. <a href="#" data-docs-goto="overview" style="color:var(--accent);text-decoration:none;">Ingestion details →</a></div>
            </div>

            <div class="docs-container">
                <div class="docs-sidebar">
                    <div class="docs-search-wrap">
                        <input id="docs-search" class="docs-search" type="search" placeholder="Search documentation…" autocomplete="off">
                    </div>

                    <div class="docs-sidebar-group">Getting Started</div>
                    <button class="docs-nav-btn active" data-tab="quickstart">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#00b894" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>
                        Quick Start
                    </button>
                    <button class="docs-nav-btn" data-tab="overview">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><polyline points="3.27 6.96 12 12.01 20.73 6.96"/><line x1="12" y1="22.08" x2="12" y2="12"/></svg>
                        DSN &amp; Ingestion API
                    </button>
                    <button class="docs-nav-btn" data-tab="ui-guide">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#74b9ff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>
                        Using the Interface
                    </button>
                    <button class="docs-nav-btn" data-tab="rest-api">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#fdcb6e" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>
                        REST API v1
                    </button>

                    <div class="docs-sidebar-group">Analytics &amp; Dashboards</div>
                    <button class="docs-nav-btn" data-tab="collecting-data">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#00cec9" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5"/><path d="M3 12c0 1.66 4 3 9 3s9-1.34 9-3"/></svg>
                        Collecting Data for Dashboards
                    </button>
                    <button class="docs-nav-btn" data-tab="dashboards">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#a29bfe" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><line x1="18" y1="20" x2="18" y2="10"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="6" y1="20" x2="6" y2="14"/></svg>
                        Dashboards &amp; Widgets
                    </button>
                    <button class="docs-nav-btn" data-tab="analytics">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#f1c40f" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><line x1="18" y1="20" x2="18" y2="10"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="6" y1="20" x2="6" y2="14"/></svg>
                        Custom Analytics Ingestion
                    </button>

                    <div class="docs-sidebar-group">AI Assistant</div>
                    <button class="docs-nav-btn" data-tab="ai-assistant">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#6c5ce7" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/><path d="M19 15l.9 2.1L22 18l-2.1.9L19 21l-.9-2.1L16 18l2.1-.9L19 15z"/></svg>
                        AI Assistant &amp; Settings
                    </button>

                    <div class="docs-sidebar-group">Platform Integrations</div>
                    <button class="docs-nav-btn" data-tab="nextjs">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="#339933" style="min-width:16px"><path d="M12 24c-.2 0-.4 0-.5-.1L3.1 19c-.4-.2-.6-.6-.6-1V8.1c0-.4.2-.8.6-1L11.5.2c.3-.2.7-.2 1 0l8.3 4.9c.4.2.6.6.6 1v9.9c0 .4-.2.8-.6 1l-8.3 4.9c-.1.1-.3.1-.5.1zM4.1 17.5l7.9 4.6 7.9-4.6V8.6l-7.9-4.6-7.9 4.6v8.9z"/></svg>
                        Node.js / Next.js
                    </button>
                    <button class="docs-nav-btn" data-tab="electron">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="#9FEAF9" stroke="#9FEAF9" stroke-width="1.5" style="min-width:16px"><circle cx="12" cy="12" r="3" fill="#9FEAF9"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(30 12 12)" fill="none"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(90 12 12)" fill="none"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(150 12 12)" fill="none"/></svg>
                        Electron Apps
                    </button>
                    <button class="docs-nav-btn" data-tab="python">
                        <svg width="16" height="16" viewBox="0 0 110 110" style="min-width:16px"><path d="M54 2C32.3 2 33.7 11.2 33.7 11.2l.1 10.3h20.6v3c0 1.8-1.4 3.2-3.2 3.2H25.4c-9 0-15.6 6.3-15.6 15.6v12.2c0 9.3 7.6 14.8 14.8 14.8h8.8v-12c0-5 4-9 9-9h20.6c5 0 9-4 9-9V21.8c0-5-4-9-9-9H54.2c-5 0-9 4.2-9 9.3l.1.5v-.1z" fill="#3776AB"/><path d="M56 108c21.7 0 20.3-9.2 20.3-9.2l-.1-10.3H55.6v-3c0-1.8 1.4-3.2 3.2-3.2h25.8c9 0 15.6-6.3 15.6-15.6V54.5c0-9.3-7.6-14.8-14.8-14.8h-8.8v12c0 5-4 9-9 9H66.6c-5 0-9 4-9 9v20.4c0 5 4 9 9 9h20.6c5 0 9-4.2 9-9.3l-.1-.5v.1z" fill="#FFE873"/><circle cx="43.5" cy="18.5" r="4.5" fill="#fff"/><circle cx="66.5" cy="91.5" r="4.5" fill="#111"/></svg>
                        Python
                    </button>
                    <button class="docs-nav-btn" data-tab="java">
                        <svg width="16" height="16" viewBox="0 0 40 40" style="min-width:16px"><path d="M15.2 2.1c-.8.8-1 1.7-.8 2.6.2.9.8 1.6 1.4 2.2.8.8 1.7 1.4 2.6 2.1 1.2.9 2.5 1.9 3.1 3.4.6 1.4.3 3-.6 4.2-1.4 1.8-3.9 2.5-6.1 2.2.5-.2.9-.6 1.2-1 .5-.7.7-1.6.5-2.5-.2-.9-.7-1.7-1.4-2.3-.9-.9-1.9-1.6-2.9-2.4-1.2-.9-2.5-2-3-3.6-.5-1.5-.2-3.2.8-4.4C11 .8 13.3.1 15.2 2.1z" fill="#EA2D42"/><path d="M22.5 5.5c-.5.6-.7 1.3-.5 2 .2.7.6 1.2 1 1.7.6.6 1.3 1.1 2 1.6.9.7 1.9 1.4 2.4 2.6.5 1.1.2 2.3-.5 3.2-1.1 1.4-3 1.9-4.7 1.7.4-.2.7-.5.9-.8.4-.5.5-1.2.4-1.9-.1-.7-.5-1.3-1-1.7-.7-.7-1.5-1.2-2.2-1.8-.9-.7-1.9-1.5-2.3-2.7-.4-1.1-.2-2.4.6-3.3 1.1-1.4 3-1.9 4.7-1.7z" fill="#F0931B"/><path d="M4 23.5c0 1.5 1.2 2.7 2.7 2.7H25c1.5 0 2.7-1.2 2.7-2.7v-7.5H4v7.5zm25.5-5.5H27v4h2.5c.8 0 1.5-.7 1.5-1.5v-1c0-.8-.7-1.5-1.5-1.5z" fill="#5382A1"/><path d="M2 30c0 .6.4 1 1 1h26c.6 0 1-.4 1-1v-1H2v1z" fill="#5382A1"/></svg>
                        Java / Spring
                    </button>
                    <button class="docs-nav-btn" data-tab="csharp">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" style="min-width:16px"><text x="2" y="17" font-size="14" font-weight="900" fill="#9B59B6" font-family="monospace">C#</text></svg>
                        C# / Unity
                    </button>
                    <button class="docs-nav-btn" data-tab="go">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" style="min-width:16px"><text x="1" y="16" font-size="13" font-weight="900" fill="#00ACD7" font-family="monospace">Go</text></svg>
                        Go
                    </button>
                    <button class="docs-nav-btn" data-tab="rust">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" style="min-width:16px"><text x="0" y="16" font-size="11" font-weight="900" fill="#e67e22" font-family="monospace">Rs</text></svg>
                        Rust
                    </button>

                    <div class="docs-sidebar-group">Operations</div>
                    <button class="docs-nav-btn" data-tab="security">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#2ecc71" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/></svg>
                        Security &amp; Privacy
                    </button>
                    <button class="docs-nav-btn" data-tab="databases">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#e67e22" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14c0 1.66 4 3 9 3s9-1.34 9-3V5"/><path d="M3 12c0 1.66 4 3 9 3s9-1.34 9-3"/></svg>
                        Databases &amp; Storage
                    </button>
                    <button class="docs-nav-btn" data-tab="monitoring">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#e74c3c" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><polyline points="22 12 18 12 15 21 9 3 6 12 2 12"/></svg>
                        Uptime Monitors
                    </button>
                    <button class="docs-nav-btn" data-tab="deployment">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#0984e3" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><rect x="2" y="2" width="20" height="8" rx="2"/><rect x="2" y="14" width="20" height="8" rx="2"/><line x1="6" y1="6" x2="6.01" y2="6"/><line x1="6" y1="18" x2="6.01" y2="18"/></svg>
                        Deployment &amp; Configuration
                    </button>
                    <button class="docs-nav-btn" data-tab="troubleshooting">
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="#fd79a8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="min-width:16px"><circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 015.83 1c0 2-3 3-3 3"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg>
                        Troubleshooting &amp; FAQ
                    </button>
                </div>

                <div class="docs-content">

                    <!-- QUICK START -->
                    <div class="doc-section active" id="doc-quickstart">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="#00b894" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>
                            Quick Start Guide
                        </h2>
                        <p class="section-lead">From an empty server to your first stored event in a few minutes. FortenLog accepts Sentry-style crash envelopes and PostHog-style analytics events — you can use one or both.</p>

                        <div class="callout callout-green">
                            <strong>Prerequisites</strong>
                            FortenLog is running (default UI/API: <code>http://localhost:3000</code>) and you are signed in. If you deploy behind a domain, replace <code>localhost:3000</code> with your server hostname throughout this guide.
                        </div>

                        <ol class="step-list">
                            <li>
                                <div>
                                    <strong>Create a project.</strong> Open <strong>Projects</strong> (<code>/projects</code>) and click <strong>New Project</strong>. FortenLog generates a project slug (or you can provide an explicit alphanumeric ID), an API key shaped like <code>fl_…</code>, and a DSN <code>http://KEY@HOST/PROJECT_ID</code>. Optionally set a GitHub repository (<code>owner/repo</code>) so the AI assistant can read source code for this project.
                                </div>
                            </li>
                            <li>
                                <div>
                                    <strong>Pick an ingestion API.</strong> Use <strong>Sentry envelopes</strong> for exceptions/stack traces or <strong>PostHog capture</strong> for product analytics. Both are described in detail under <em>DSN &amp; Ingestion API</em> and <em>Collecting Data for Dashboards</em>.
                                </div>
                            </li>
                            <li>
                                <div>
                                    <strong>Send a test event with curl.</strong> The quickest check is a PostHog-style capture:
                                </div>
                            </li>
                        </ol>

                        <div class="code-box">
                            <div class="code-header"><span>Terminal — test analytics event</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -X POST "http://localhost:3000/capture/" \\
  -H "Content-Type: application/json" \\
  -d '{
    "api_key": "<span class="active-key">[API_KEY]</span>",
    "event": "app_started",
    "properties": {
      "distinct_id": "user_42",
      "$os": "Windows",
      "$browser": "Electron",
      "$release": "1.0.0",
      "$environment": "production",
      "platform": "desktop"
    }
  }'

# Any 2xx response means the event was accepted into the write queue.
# The API key may also be passed as ?api_key=... or token in the JSON body.</pre>
                        </div>

                        <p>Or send a Sentry envelope:</p>

                        <div class="code-box">
                            <div class="code-header"><span>Terminal — test Sentry envelope</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -X POST "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>" \\
  -H "Content-Type: application/x-sentry-envelope" \\
  -d '{"event_id":"0123456789abcdef0123456789abcdef"}
{"type":"event"}
{"message":"Manual test event","release":"1.0.0","environment":"production","exception":{"values":[{"type":"TestError","value":"Hello from curl"}]}}'</pre>
                        </div>

                        <ol class="step-list" start="4">
                            <li>
                                <div>
                                    <strong>Verify the event.</strong> Open <strong>Event Explorer</strong> (<code>/explore</code>), filter by your project, and search for <code>app_started</code> or <code>TestError</code>. New events are flushed in background batches (about once per second or every 500 events).
                                </div>
                            </li>
                            <li>
                                <div>
                                    <strong>Build a dashboard.</strong> Open <strong>Custom Dashboards</strong> (<code>/dashboard_builder</code>), select the project, and add widgets from templates, presets or the metric catalog — or ask the <strong>AI Assistant</strong> to design one for you and accept its proposal.
                                </div>
                            </li>
                        </ol>

                        <div class="callout callout-yellow">
                            <strong>One project per dashboard / analytics view</strong>
                            Analytics &amp; Insights and custom metrics are always scoped to a single project. Selecting “All Projects” shows a project picker instead of aggregated analytics. Use API keys/scopes or separate projects to fragment data intentionally.
                        </div>

                        <div class="callout callout-purple">
                            <strong>DSN numeric ID quirk</strong>
                            Official Sentry SDKs validate that the DSN project id is numeric. FortenLog project IDs may be slugs. Use the SDK's <code>tunnel</code> option pointing at <code>/api/&lt;PROJECT_ID&gt;/envelope/?sentry_key=&lt;API_KEY&gt;</code>, or create the project with a numeric ID (for example <code>1</code>). Each integration guide below shows the exact setup.
                        </div>

                        <h3>What to configure next</h3>
                        <ul>
                            <li><strong>Retention</strong> — per-project retention days (default 14, configurable in project settings).</li>
                            <li><strong>Uptime monitors</strong> — periodic HTTP(S) probes with status, latency and 24-hour uptime percentage.</li>
                            <li><strong>API tokens</strong> — scoped read/write tokens for <code>/v1</code> automation under <strong>Settings → API Keys</strong>.</li>
                            <li><strong>AI assistant</strong> — configure a provider, API key, model and limits under <strong>AI → AI Settings</strong>.</li>
                        </ul>
                    </div>

                    <!-- OVERVIEW / INGESTION -->
                    <div class="doc-section" id="doc-overview">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><polyline points="3.27 6.96 12 12.01 20.73 6.96"/><line x1="12" y1="22.08" x2="12" y2="12"/></svg>
                            DSN &amp; Ingestion API
                        </h2>
                        <p class="section-lead">FortenLog exposes two public, CORS-enabled ingestion surfaces. Both enqueue events into a bounded in-memory channel and persist them asynchronously; neither requires a session.</p>

                        <h3>Ingestion Endpoints</h3>
                        <table class="param-table">
                            <thead><tr><th>Method &amp; Path</th><th>Source</th><th>Notes</th></tr></thead>
                            <tbody>
                                <tr>
                                    <td><span class="badge-method post">POST</span><code>/api/:project_id/envelope/</code></td>
                                    <td>Sentry-compatible</td>
                                    <td>Accepts standard Sentry envelopes. Auth via <code>?sentry_key=</code> or <code>X-Sentry-Auth</code> header.</td>
                                </tr>
                                <tr>
                                    <td><span class="badge-method post">POST</span><code>/capture</code>, <code>/capture/</code>, <code>/batch</code>, <code>/batch/</code></td>
                                    <td>PostHog-compatible</td>
                                    <td>All four paths hit the same handler. A JSON array or <code>{"batch":[...]}</code> is accepted as a batch; a body containing only <code>api_key</code> returns <code>200</code> as a heartbeat.</td>
                                </tr>
                                <tr>
                                    <td><span class="badge-method get">GET</span><code>/api/system/health</code></td>
                                    <td>Health check</td>
                                    <td>Returns <code>{"status":"ok"}</code>.</td>
                                </tr>
                            </tbody>
                        </table>

                        <p>There is no <code>/store/</code> endpoint and no <code>/api/decide/</code> feature-flag endpoint. Any other path returns <code>404</code>.</p>

                        <h3>Authentication</h3>
                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>Sentry Envelope</h4>
                                <p>Project is identified by the URL <code>:project_id</code>. The key must match the project API key: either query param <code>sentry_key=&lt;key&gt;</code> or the <code>X-Sentry-Auth</code> header containing <code>sentry_key=&lt;key&gt;</code>. Comparison is constant-time. Any auth failure returns <code>401</code> with <code>Connection: close</code> — the server never reveals whether the project exists.</p>
                            </div>
                            <div class="info-panel">
                                <h4>PostHog Capture</h4>
                                <p>The key is looked up in query <code>api_key</code> / <code>token</code>, then JSON top-level <code>api_key</code>, then <code>token</code>, then <code>properties.token</code>. Unknown or missing key returns <code>401</code>.</p>
                            </div>
                        </div>

                        <h3>Limits and rate limiting</h3>
                        <table class="param-table">
                            <thead><tr><th>Limit</th><th>Value</th><th>Applies to</th></tr></thead>
                            <tbody>
                                <tr><td>Public request body size</td><td>512 KB</td><td>All public routes</td></tr>
                                <tr><td>Per-IP rate limit</td><td>100 requests / 60 s → <code>429</code></td><td>Both ingestion surfaces. Sentry skips the check for loopback; capture does not.</td></tr>
                                <tr><td>Project + IP burst</td><td>5 events / 200 KB per 10 minutes → <code>429 retry 600</code></td><td>Both; Sentry skips for loopback.</td></tr>
                                <tr><td>Project + IP daily</td><td>10 events per 24 hours → <code>429 retry 600</code></td><td>Both; Sentry skips for loopback.</td></tr>
                                <tr><td>Envelope size</td><td>50 lines, 256 KB per line → <code>400</code></td><td>Sentry envelope</td></tr>
                                <tr><td>Capture batch size</td><td>500 events → <code>413</code></td><td>PostHog batch</td></tr>
                                <tr><td>Capture event payload</td><td>512 KB; larger payloads are truncated with <code>...[TRUNCATED]</code></td><td>Each event</td></tr>
                                <tr><td>Duplicate suppression</td><td>More than 50 identical fingerprint+user hits per cache window are skipped with <code>200</code></td><td>Both</td></tr>
                                <tr><td>Queue backpressure</td><td>If the in-memory queue is full: <code>429 retry 1</code></td><td>Both</td></tr>
                            </tbody>
                        </table>

                        <h3>Sentry envelope parsing</h3>
                        <p>Each line of the envelope is parsed independently and PII-stripped. FortenLog extracts:</p>
                        <ul>
                            <li><code>type</code> (for session lines), <code>status</code> (session status, default <code>ok</code>).</li>
                            <li><code>exception.values[0].type</code> (default <code>Error</code>), <code>.value</code> (default <code>Unknown</code>), and the last frame of <code>stacktrace.frames</code> to build <code>culprit = "&lt;filename&gt; in &lt;function&gt;"</code>.</li>
                            <li>Fallback <code>message</code> / <code>logentry.message</code> when no exception is present.</li>
                            <li><code>contexts.os.name</code>, <code>contexts.browser.name</code>, <code>contexts.geo.country_code</code>, <code>contexts.device.id</code> (stored as HWID), <code>release</code>, <code>environment</code>.</li>
                        </ul>
                        <p>An event with neither an exception nor a message/logentry is rejected with <code>400</code>. A pure session heartbeat line returns <code>200</code> and does not create an event row. Stored title format is <code>"Type: value"</code>; event timestamp is server receive time.</p>

                        <h3>PostHog capture parsing</h3>
                        <ul>
                            <li>Event name comes from <code>event</code> (otherwise <code>unnamed_event</code>); <code>distinct_id</code> from top level or <code>properties.distinct_id</code>, falling back to <code>"anon"</code>.</li>
                            <li>Recognized properties: <code>$os</code> (normalized), <code>$browser</code>, <code>$geoip_country_code</code> / <code>country_code</code> / <code>$country</code>, <code>$release</code>, <code>$environment</code>. Everything else stays available as custom properties.</li>
                            <li>Timestamps come from top-level <code>timestamp</code> or <code>properties.timestamp</code> (RFC3339). If the timestamp is more than 24 hours away from server time in either direction, server time is used.</li>
                            <li>Storage: JSON payload is zstd-compressed and assigned <code>event_type = "posthog"</code>, <code>title = event_name</code>, <code>hwid = distinct_id</code>.</li>
                        </ul>

                        <h3>Test Connection (curl)</h3>
                        <p>Send a Sentry error event:</p>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -i -X POST "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>" \\
  -H "Content-Type: application/x-sentry-envelope" \\
  --data-binary $'{"event_id":"0123456789abcdef0123456789abcdef"}\\n{"type":"event"}\\n{"exception":{"values":[{"type":"RuntimeError","value":"Test error"}]},"release":"1.0.0","environment":"production"}'</pre>
                        </div>
                        <p>Send a PostHog analytics event:</p>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -i -X POST "http://localhost:3000/capture/" \\
  -H "Content-Type: application/json" \\
  -d '{"api_key":"<span class="active-key">[API_KEY]</span>","event":"test_event","properties":{"distinct_id":"dev_1","$os":"Linux","$release":"1.0.0"}}'</pre>
                        </div>
                    </div>

                    <!-- UI GUIDE -->
                    <div class="doc-section" id="doc-ui-guide">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="#74b9ff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>
                            Using the Interface
                        </h2>
                        <p class="section-lead">A tour of the real screens and routes in FortenLog. The project selector in the header controls which project the current view shows.</p>

                        <div class="callout callout-purple">
                            <strong>Navigation helper</strong>
                            You can navigate from the browser console with <code>window.navigate('issues')</code>, <code>window.navigate('dashboard_builder')</code>, <code>window.navigate('ai_settings')</code>, etc. The current project is kept in the <code>?project=&lt;id&gt;</code> query string.
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(231,76,60,0.1);">🐛</div>Issues (<code>/issues</code>)</h4>
                            <p>Primary error-triage screen listing issues (grouped Sentry errors) with project selector, status/search/sort filters, density controls and CSV export.</p>
                            <ul>
                                <li><strong>Issue detail</strong> opens at <code>/issues?issue=&lt;issue_id&gt;&amp;issueProject=&lt;project_id&gt;</code> and shows an event navigator, search and facet filters (environment, release, OS, browser, region, event type, IP), tabs (Highlights, Stack Trace, Breadcrumbs, Tags, Context, Events, Users, JSON), stack trace controls (order, in-app only, code context, frame search) and breadcrumb filters.</li>
                                <li><strong>Triage actions</strong> — mark resolved/unhandled, set <code>resolved_in_version</code>, suppress, delete individual events or clear project data.</li>
                                <li><strong>Duplicate suppression</strong> — repeated identical fingerprints from the same user are skipped after 50 hits per cache window to prevent runaway spam; the issue still tracks the first hits.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(162,122,245,0.1);">📊</div>Analytics &amp; Insights (<code>/analytics</code>)</h4>
                            <p>Per-project overview. When <strong>All Projects</strong> is selected the view asks you to pick a concrete project — analytics are never aggregated across projects.</p>
                            <ul>
                                <li><strong>Summary tiles and charts</strong> — event volume, active users, errors and event cards.</li>
                                <li><strong>OS and browser/runtime breakdowns</strong> — displayed as percentage shares of unique users (<code>formatShare</code>: whole percent, one decimal ≥1%, two decimals &lt;1%); counts remain available in tooltips.</li>
                                <li><strong>Release table</strong> — version, stability %, adoption % with progress bar and user counts.</li>
                                <li><strong>Region data</strong> comes from explicit geo context or trusted edge headers, not from guessing IP hashes.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(241,196,15,0.1);">🔎</div>Event Explorer (<code>/explore</code>)</h4>
                            <p>Raw event browser across projects. There is no SQL console; filtering uses the form controls and server-side queries.</p>
                            <ul>
                                <li><strong>Filters</strong> — text search, event type, OS/platform, plus pagination and refresh.</li>
                                <li><strong>Event detail</strong> — inspect the decompressed JSON payload, metadata and copy the raw JSON.</li>
                                <li><strong>Export</strong> — download the filtered result set as CSV via <code>/api/explorer/export</code>.</li>
                                <li><strong>Cleanup</strong> — select rows for bulk delete.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(0,206,201,0.1);">📈</div>Custom Dashboards (<code>/dashboard_builder</code>)</h4>
                            <p>Visual builder for per-project dashboards composed of metric widgets. See <em>Dashboards &amp; Widgets</em> for the full schema.</p>
                            <ul>
                                <li><strong>Toolbar</strong> — project, dashboard, date range, granularity (day/week/month), from/to, version and OS filters, language (EN/RU).</li>
                                <li><strong>Actions</strong> — Templates, Refresh, Metrics Settings, Export JSON, Import JSON, Delete Dashboard, Save Dashboard, Add Widget.</li>
                                <li><strong>Widgets</strong> — add from templates, presets, metric catalog or raw JSON; KPI widgets are sorted first; edit title, query, chart, unit, palette, width (1–4), height (small/medium/large), legend, gridlines and axis labels.</li>
                                <li><strong>Metrics Settings</strong> — edit the project's metric catalog JSON (sections, metrics, property aliases) and reload or save it.</li>
                                <li><strong>Draft persistence</strong> — unsaved changes are kept in browser <code>localStorage</code>.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(108,92,231,0.15);">🤖</div>AI Assistant (<code>/ai</code>) &amp; AI Settings (<code>/ai-settings</code>)</h4>
                            <p>Separate AI section with multiple parallel chats and a dedicated admin settings page.</p>
                            <ul>
                                <li><strong>Chats</strong> — create a chat for a concrete project, switch between chats (each keeps its own draft, messages and proposals), Clear history, Delete chat.</li>
                                <li><strong>Step-by-step progress</strong> — the user message appears immediately, and while the agent plans and runs tool steps the UI shows a collapsible <em>Agent activity</em> panel with live step status; the composer stays pinned at the bottom of the full-height chat view.</li>
                                <li><strong>Stop button</strong> — while the agent is working the composer shows <strong>Stop</strong>. It cancels the in-flight provider call or tool round; the chat records <em>Generation stopped by user.</em> and any dashboard proposals created so far stay available for Accept/Reject. The chat is immediately usable again.</li>
                                <li><strong>Documentation-aware</strong> — the assistant reads this built-in documentation through <code>list_docs</code>, <code>search_docs</code> and <code>read_docs</code>, so it can answer questions about the UI, the REST API <code>/v1</code>, Sentry/PostHog SDKs (Next.js, Electron, Python, Java, C#, Go, Rust), deployment and troubleshooting.</li>
                                <li><strong>Proposals</strong> — the assistant proposes dashboard changes; you Accept, Reject or Revert (within the rollback window) directly in the chat.</li>
                                <li><strong>AI Settings</strong> (admins) — provider, base URL, API format, model search, credentials, limits (including request <code>timeout_sec</code>, 5–1800s, default 300), GitHub token and token usage statistics.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(46,204,113,0.1);">🗂️</div>Projects, Storage &amp; Users</h4>
                            <ul>
                                <li><strong>Project Registry (<code>/projects</code>)</strong> — create/edit projects, copy DSN/API key, set retention days, cache size MB and GitHub repo link; delete projects.</li>
                                <li><strong>Storage &amp; Backups (<code>/storage</code>)</strong> — database sizes, free disk space, per-project backup/VACUUM, system backups, restore/delete, maintenance compression.</li>
                                <li><strong>User Registry (<code>/users</code>)</strong> — admins can create/edit users, assign roles and per-user allowed projects. Initial and reset password forms include an optional <strong>Generate</strong> button that fills a random cryptographically strong password (20 chars, upper/lower/digit/symbol) and reveals it for copying.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(231,76,60,0.1);">🟢</div>Uptime Monitors (<code>/uptime</code>)</h4>
                            <ul>
                                <li>Create HTTP(S) monitors per project with a name, URL and interval (10 seconds to 24 hours; default 60).</li>
                                <li>See current status, last response code, average latency and 24-hour uptime percentage, plus recent check logs.</li>
                                <li>State changes are logged to the server log (<code>[SYSTEM_ALERT]</code> / <code>[SYSTEM_INFO]</code>). There is no SMTP/webhook alert delivery and no TLS-certificate expiry tracking.</li>
                            </ul>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(46,204,113,0.1);">⚙️</div>Settings, Security, Audit &amp; Diagnostics</h4>
                            <ul>
                                <li><strong>Server Settings (<code>/settings</code>)</strong> — system settings (retention, PII anonymization, auto-vacuum), notification channel configuration UI (SMTP/Webhook forms), security profile, session/login history.</li>
                                <li><strong>API Keys (<code>/api-keys</code>)</strong> — create scoped <code>flpat_</code> tokens with project binding, expiry, IP allowlist; rotate/revoke.</li>
                                <li><strong>Global Audit Log (<code>/audit</code>)</strong> — admin actions with masked IPs; administrators can clear the log (logged as an audit action).</li>
                                <li><strong>System Diagnostics (<code>/performance</code>)</strong> — CPU/RAM, ingestion metrics and internal errors.</li>
                                <li><strong>Security profile (<code>/security</code>)</strong> — password change, TOTP setup, WebAuthn registration UI and session controls.</li>
                            </ul>
                            <div class="callout callout-yellow">
                                <strong>Security feature status</strong>
                                TOTP enrollment/verification endpoints exist, but full 2FA enforcement at login is not implemented yet. WebAuthn endpoints are mock implementations disabled unless <code>FORTENLOG_ALLOW_MOCK_WEBAUTHN=true</code>. Use strong unique passwords and restrict access to the admin panel.
                            </div>
                        </div>

                        <div class="ui-screen-card">
                            <h4><div class="screen-icon" style="background:rgba(162,122,245,0.1);">📚</div>Documentation (<code>/docs</code>)</h4>
                            <p>This page. Use the search box to filter topics, the per-section table of contents to jump around, and the project selector at the top to auto-fill credentials in code examples.</p>
                        </div>
                    </div>

                    <!-- REST API -->
                    <div class="doc-section" id="doc-rest-api">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="#fdcb6e" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>
                            REST API v1
                        </h2>
                        <p class="section-lead">Scoped Bearer-token API for reading telemetry and, with the write scope, triaging issues. Tokens are created under <strong>Settings → API Keys</strong>.</p>

                        <h3>Authentication</h3>
                        <div class="code-box">
                            <div class="code-header"><span>HTTP Header</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">Authorization: Bearer flpat_&lt;64 hex characters&gt;</pre>
                        </div>
                        <ul>
                            <li>Token format: <code>flpat_</code> + 64 hex characters (256-bit secret). Only a SHA-256 hash is stored; the full token is shown once at creation or rotation.</li>
                            <li>Tokens never grant administrative access. Each token is bound to one or more projects (or <code>*</code>) and a set of scopes.</li>
                            <li>Optional expiry (days or permanent), optional IPv4/IPv6/CIDR allowlist, per-token rate limits, revocation and rotation. Audit entries never contain the secret.</li>
                            <li><code>401</code> — missing/expired/revoked token; <code>403</code> — missing scope or project/IP permission; <code>404</code> — resource outside allowed projects or missing; <code>429</code> — rate limit.</li>
                        </ul>

                        <h3>Scopes</h3>
                        <table class="param-table">
                            <thead><tr><th>Scope</th><th>Used by</th></tr></thead>
                            <tbody>
                                <tr><td><code>projects:read</code></td><td><code>GET /v1/projects</code>, <code>GET /v1/projects/:project_id</code> (legacy <code>stats:read</code> also accepted)</td></tr>
                                <tr><td><code>releases:read</code></td><td><code>GET /v1/projects/:project_id/releases</code></td></tr>
                                <tr><td><code>issues:read</code></td><td>Issue list/detail and issue events</td></tr>
                                <tr><td><code>issues:write</code></td><td><code>PATCH /v1/projects/:project_id/issues/:issue_id</code> (strict triage body only)</td></tr>
                                <tr><td><code>events:read</code></td><td>Events list and event detail</td></tr>
                                <tr><td><code>stats:read</code></td><td>Stats; accepted as legacy fallback for analytics/sessions/project listing</td></tr>
                                <tr><td><code>analytics:read</code></td><td>Analytics endpoint (or legacy <code>stats:read</code>)</td></tr>
                                <tr><td><code>sessions:read</code></td><td>Sessions endpoint (or legacy <code>stats:read</code>)</td></tr>
                                <tr><td><code>uptime:read</code></td><td>Uptime monitors and logs</td></tr>
                            </tbody>
                        </table>

                        <h3>Endpoints</h3>
                        <table class="param-table">
                            <thead><tr><th style="width:90px">Method</th><th>Path</th><th>Scope</th><th>Description</th></tr></thead>
                            <tbody>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/system</code></td><td>any valid key</td><td>Version, accessible project count/list (no existence leak for other projects).</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects</code></td><td><code>projects:read</code> / <code>stats:read</code></td><td>List projects accessible to this key.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id</code></td><td><code>projects:read</code> / <code>stats:read</code></td><td>Project metadata.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/releases</code></td><td><code>releases:read</code></td><td>Release versions observed in project data.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/issues</code></td><td><code>issues:read</code></td><td>List issues. Query: <code>limit</code> (1–500, default 50), <code>offset</code>, <code>status</code>, <code>q</code>, <code>sort</code>.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/issues/:issue_id</code></td><td><code>issues:read</code></td><td>Issue detail.</td></tr>
                                <tr><td><span class="badge-method patch">PATCH</span></td><td><code>/v1/projects/:project_id/issues/:issue_id</code></td><td><code>issues:write</code></td><td>Triage only. Body may contain <code>status</code> (<code>resolved</code>/<code>unhandled</code>), <code>resolved_in_version</code>, <code>is_suppressed</code>. Returns <code>204</code>; unknown fields are rejected.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/issues/:issue_id/events</code></td><td><code>events:read</code></td><td>Events belonging to an issue.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/issues/:issue_id/events/:event_id</code></td><td><code>events:read</code></td><td>Single event with decompressed payload.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/events</code></td><td><code>events:read</code></td><td>Raw events; supports <code>limit</code>, <code>offset</code>, <code>event_type</code>, <code>environment</code>, <code>release</code>, <code>since</code>, <code>until</code>.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/stats</code></td><td><code>stats:read</code></td><td>Aggregated project stats (events, issues, top OS/browser/release/environment).</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/analytics</code></td><td><code>analytics:read</code> / <code>stats:read</code></td><td>Analytics timeseries; query <code>since</code>, <code>until</code>, <code>granularity</code> (day/week/month).</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/sessions</code></td><td><code>sessions:read</code> / <code>stats:read</code></td><td>Session/crash rate data; <code>limit</code>, <code>offset</code>.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/uptime</code></td><td><code>uptime:read</code></td><td>Monitors with 24h SLA fields.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/v1/projects/:project_id/uptime/:monitor_id/logs</code></td><td><code>uptime:read</code></td><td>Recent check logs; <code>limit</code> (default 100), <code>since</code>.</td></tr>
                            </tbody>
                        </table>

                        <h3>Examples</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">export FORTENLOG_TOKEN="flpat_&lt;your_token_here&gt;"
BASE="http://localhost:3000"

# List allowed projects
curl -H "Authorization: Bearer $FORTENLOG_TOKEN" "$BASE/v1/projects"

# List unhandled issues
curl -H "Authorization: Bearer $FORTENLOG_TOKEN" \\
  "$BASE/v1/projects/<span class="active-project">[PROJECT_ID]</span>/issues?status=unhandled&amp;limit=25"

# Resolve an issue (requires issues:write)
curl -X PATCH -H "Authorization: Bearer $FORTENLOG_TOKEN" \\
  -H "Content-Type: application/json" \\
  -d '{"status":"resolved","resolved_in_version":"1.2.0"}' \\
  "$BASE/v1/projects/<span class="active-project">[PROJECT_ID]</span>/issues/ISSUE_ID"</pre>
                        </div>

                        <div class="callout callout-red">
                            <strong>Keep tokens secret</strong>
                            Never put tokens in query strings, source control, logs or shell history. Use a secret manager and rotate if leaked. The admin management endpoints live under <code>/api/system/api-keys</code> and require an admin session (not an API token).
                        </div>
                    </div>

                    <!-- COLLECTING DATA -->
                    <div class="doc-section" id="doc-collecting-data">
                        <h2><span>🧩</span> Collecting Data for Dashboards</h2>
                        <p class="section-lead">Dashboards are only as useful as the events and properties behind them. This guide explains exactly what to send so the metric engine can aggregate it, how properties map to query fields, and how to verify data before building charts.</p>

                        <h3>1. Which ingestion path to choose?</h3>
                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>Product analytics (PostHog capture)</h4>
                                <p>Use <code>/capture</code> or <code>/batch</code> for user actions, feature usage, funnels, retention, distributions and numeric measurements. Events carry arbitrary properties and a <code>distinct_id</code>.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Errors and sessions (Sentry envelope)</h4>
                                <p>Use <code>/api/:project_id/envelope/</code> from Sentry SDKs. Events get <code>event_type = "sentry"</code> and appear mostly as issues; <code>event_kind: "sentry"</code> in metric queries selects them (for example error-free users, errors over time).</p>
                            </div>
                        </div>

                        <h3>2. Get the project API key</h3>
                        <p>Open <strong>Projects</strong> (<code>/projects</code>). Each project row shows its DSN <code>http://KEY@HOST/PROJECT_ID</code> and the API key. Pick a project in the selector at the top of this page to fill <span class="active-key">[API_KEY]</span> and <span class="active-project">[PROJECT_ID]</span> in all examples.</p>

                        <h3>3. Sending events — raw HTTP</h3>
                        <h4>Single event</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -X POST "http://localhost:3000/capture/" \\
  -H "Content-Type: application/json" \\
  -d '{
    "api_key": "<span class="active-key">[API_KEY]</span>",
    "event": "screen_viewed",
    "timestamp": "2026-01-15T12:30:00Z",
    "properties": {
      "distinct_id": "user_42",
      "$os": "Windows",
      "$browser": "Electron",
      "$release": "2.4.0",
      "$environment": "production",
      "$geoip_country_code": "DE",
      "screen": "settings",
      "theme": "dark",
      "duration_ms": 820,
      "ram_total": 17179869184,
      "arch": "x86_64",
      "os_version": "11"
    }
  }'</pre>
                        </div>

                        <h4>Batch (up to 500 events)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal — /batch/</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -X POST "http://localhost:3000/batch/" \\
  -H "Content-Type: application/json" \\
  -d '{
    "api_key": "<span class="active-key">[API_KEY]</span>",
    "batch": [
      {"event":"app_started","properties":{"distinct_id":"user_42","$os":"Windows","$release":"2.4.0"}},
      {"event":"checkout_started","properties":{"distinct_id":"user_42","cart_value":49.9,"items":2}},
      {"event":"purchase_completed","properties":{"distinct_id":"user_42","cart_value":49.9,"currency":"USD"}}
    ]
  }'

# A bare JSON array of events is also accepted on /capture, /capture/, /batch or /batch/.
# Exceeding 500 events in one batch returns 413.</pre>
                        </div>

                        <h3>4. Event naming and recommended event set</h3>
                        <p>Use stable, snake_case event names. Dashboards filter by exact event names (with <code>*</code> meaning “any event”), so renaming events later breaks history.</p>
                        <table class="param-table">
                            <thead><tr><th>Event</th><th>Suggested properties</th><th>Enables</th></tr></thead>
                            <tbody>
                                <tr><td><code>app_started</code></td><td><code>duration_ms</code>, <code>$release</code></td><td>DAU/WAU, version adoption, startup stats</td></tr>
                                <tr><td><code>screen_viewed</code></td><td><code>screen</code>, <code>duration_ms</code></td><td>Screen distribution, engagement time</td></tr>
                                <tr><td><code>button_clicked</code></td><td><code>button_id</code>, <code>screen</code></td><td>Feature usage, funnels</td></tr>
                                <tr><td><code>feature_used</code></td><td><code>feature</code>, <code>enabled</code></td><td>Adoption breakdowns by property</td></tr>
                                <tr><td><code>checkout_started</code></td><td><code>cart_value</code>, <code>items</code></td><td>Funnel step 1</td></tr>
                                <tr><td><code>checkout_failed</code></td><td><code>reason</code>, <code>error_code</code></td><td>Failure analysis, paired outcomes</td></tr>
                                <tr><td><code>purchase_completed</code></td><td><code>cart_value</code>, <code>currency</code></td><td>Conversion funnel, sum/stat metrics</td></tr>
                                <tr><td><code>job_finished</code></td><td><code>duration_ms</code>, <code>records</code>, <code>exit_code</code></td><td>Percentiles (P50/P95), ratios, sums</td></tr>
                            </tbody>
                        </table>

                        <h3>5. Standard properties mapped to engine fields</h3>
                        <p>FortenLog normalizes incoming properties into fields the metric engine can filter and group by:</p>
                        <table class="param-table">
                            <thead><tr><th>Engine field</th><th>Source (PostHog / Sentry)</th><th>Default property aliases (configurable)</th></tr></thead>
                            <tbody>
                                <tr><td><code>name</code></td><td>PostHog <code>event</code>; Sentry <code>"Type: value"</code> title</td><td>—</td></tr>
                                <tr><td><code>kind</code></td><td><code>posthog</code> or <code>sentry</code></td><td>—</td></tr>
                                <tr><td><code>os</code></td><td>PostHog <code>$os</code>, <code>os</code>, <code>os_platform</code>; Sentry <code>contexts.os.name</code></td><td><code>["$os","os","os_platform"]</code></td></tr>
                                <tr><td><code>version</code></td><td>PostHog <code>$release</code>; Sentry <code>release</code></td><td><code>["version","app_version","release_version"]</code></td></tr>
                                <tr><td><code>arch</code></td><td>custom property</td><td><code>["arch","os_arch","cpu_arch"]</code></td></tr>
                                <tr><td><code>os_version</code></td><td>custom property</td><td><code>["os_version"]</code></td></tr>
                                <tr><td><code>ram_bytes</code></td><td>custom numeric property</td><td><code>["ram_total","ram_bytes","memory_size"]</code></td></tr>
                                <tr><td><code>user</code></td><td>PostHog <code>distinct_id</code>; Sentry <code>contexts.device.id</code></td><td>—</td></tr>
                                <tr><td><code>environment</code></td><td>PostHog <code>$environment</code>; Sentry <code>environment</code></td><td>—</td></tr>
                                <tr><td><code>prop:&lt;key&gt;</code></td><td>Any PostHog event property, e.g. <code>prop:screen</code></td><td>Also reachable as bare <code>screen</code></td></tr>
                                <tr><td><code>$set:&lt;key&gt;</code></td><td>User properties set via identify (<code>$set</code>)</td><td>—</td></tr>
                            </tbody>
                        </table>
                        <p>Read the aliases from the merged metric config; override them per project in <strong>Dashboards → Metrics Settings → settings</strong> (JSON). In metric conditions you can use <code>ram_total</code> (aliased to <code>ram_bytes</code>) or the canonical <code>ram_bytes</code>.</p>
                        <div class="callout callout-yellow">
                            <strong>Numeric values matter</strong>
                            Properties used in <code>sum_series</code>, <code>sum_rows</code>, <code>stats</code>, <code>percent_of_sum</code> or numeric comparisons (<code>gt</code>, <code>gte</code>, …) must be numbers, not strings. Booleans/strings are ignored by numeric aggregations.
                        </div>

                        <h3>6. Custom property examples</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Payloads for different chart types</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">// Distribution / breakdown by property
{"event":"feature_used","properties":{"distinct_id":"u1","feature":"dark_mode","plan":"pro"}}
// -> query: {"type":"distribution","dimension":"prop:feature","unique_users":true}

// Funnel: three ordered events per user
{"event":"checkout_started","properties":{"distinct_id":"u1"}}
{"event":"payment_submitted","properties":{"distinct_id":"u1"}}
{"event":"purchase_completed","properties":{"distinct_id":"u1","cart_value":49.9}}

// Numeric stats (P50/P95)
{"event":"job_finished","properties":{"distinct_id":"ci","duration_ms":1420,"records":5000}}

// Sum over time and percent of sum
{"event":"purchase_completed","properties":{"distinct_id":"u1","revenue":49.9,"cost":21.5}}

// Paired outcomes: start followed by end with a success/failure field
{"event":"sync_started","properties":{"distinct_id":"u1"}}
{"event":"sync_finished","properties":{"distinct_id":"u1","exit_code":0}}</pre>
                        </div>

                        <h3>7. Property-based filtering</h3>
                        <p>Every selector accepts conditions: <code>{"field":"...","op":"...","value":...}</code>. Supported operators: <code>eq</code>, <code>ne</code>, <code>exists</code>, <code>not_exists</code>, <code>gt</code>, <code>gte</code>, <code>lt</code>, <code>lte</code>, <code>in</code>, <code>contains</code>. Use <code>where</code> or <code>conditions</code> (aliases at the query top level).</p>
                        <div class="code-box">
                            <div class="code-header"><span>Selector example</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "type": "unique_users_series",
  "events": ["app_started"],
  "event_kind": "posthog",
  "conditions": [
    {"field": "version", "op": "eq", "value": "2.4.0"},
    {"field": "prop:channel", "op": "in", "value": ["stable", "beta"]},
    {"field": "ram_bytes", "op": "gte", "value": 8589934592}
  ]
}</pre>
                        </div>

                        <h3>8. Common pitfalls</h3>
                        <ul>
                            <li><strong>“All projects” is not valid for metrics.</strong> Dashboards and AI tools always target one concrete project id.</li>
                            <li><strong>Timestamps:</strong> timestamps more than 24 hours away from server time are replaced with server time. Send RFC3339 UTC timestamps.</li>
                            <li><strong>Rate limits:</strong> default per-IP limit is 100 requests/60 s; per project+IP, 5 events / 200 KB per 10 minutes and 10 events per 24 hours. Use batches (up to 500 events) and a stable sender identity. Local sentry path bypasses project limits for loopback only.</li>
                            <li><strong>Body/payload limits:</strong> public requests are capped at 512 KB; capture events above 512 KB are truncated; envelopes allow at most 50 lines and 256 KB per line.</li>
                            <li><strong>Distinct ID:</strong> if omitted, events are attributed to <code>anon</code>. Set <code>distinct_id</code> for user-based metrics, funnels and retention.</li>
                            <li><strong>Environment/release:</strong> send <code>$environment</code> and <code>$release</code> (or use Sentry release/environment) so version filters and release adoption charts work.</li>
                            <li><strong>PII:</strong> common sensitive keys (passwords, tokens, emails, API keys) are removed before storage; IP addresses are masked. Do not rely on telemetry to carry secrets.</li>
                        </ul>

                        <h3>9. Verify data before charting</h3>
                        <ol>
                            <li>Open <strong>Event Explorer</strong> and find an event by name/project.</li>
                            <li>Open <strong>Custom Dashboards</strong>, select the project, click <strong>Add Widget</strong> and pick a preset such as <em>Events Over Time</em>.</li>
                            <li>Use <strong>AI Assistant</strong>: ask “show event names and properties in project X” or “build a dashboard for checkout funnel”. It calls preview tools (<code>run_metric</code>) and returns proposed dashboards for acceptance.</li>
                        </ol>
                    </div>

                    <!-- DASHBOARDS -->
                    <div class="doc-section" id="doc-dashboards">
                        <h2><span>📊</span> Dashboards &amp; Widgets</h2>
                        <p class="section-lead">Custom dashboards are stored as JSON arrays of widgets in the system database. Widgets use the metrics engine; the same JSON can be exported, imported, crafted by hand, or proposed by the AI assistant.</p>

                        <h3>1. Dashboard storage and workflow</h3>
                        <ul>
                            <li><strong>Per-user dashboards</strong> are saved through <code>/api/dashboards</code> with a concrete <code>project_id</code> (or <code>all</code> only for dashboards not bound to a project). Non-admins only see and edit their own dashboards; accessing another user's dashboard id returns <code>403</code>.</li>
                            <li><strong>UI builder</strong> (<code>/dashboard_builder</code>) saves the whole widget array, keeps unsaved drafts in localStorage, and supports Export/Import JSON and Save/Delete.</li>
                            <li><strong>AI proposals</strong> never write dashboards directly: they create pending proposals which you accept or reject in the chat. Accepted proposals can be reverted for a configurable window (default 60 minutes) unless overwritten by later changes.</li>
                        </ul>

                        <h3>2. Widget object</h3>
                        <p>Current widgets use <code>engine: "metrics"</code>:</p>
                        <div class="code-box">
                            <div class="code-header"><span>Widget JSON</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "engine": "metrics",
  "presetId": "",
  "title": "Daily Active Users",
  "projectId": "<span class="active-project">[PROJECT_ID]</span>",
  "metric": {
    "id": "main",
    "unit": "users",
    "kind": "timeseries",
    "chart": "line",
    "query": {
      "type": "unique_users_series",
      "events": ["*"],
      "conditions": []
    },
    "description": "Unique users with at least one event per day",
    "note": ""
  },
  "widthSpan": "2",
  "heightSpan": "medium",
  "colorPalette": "neon_grape",
  "showLegend": true,
  "showGridlines": true,
  "xAxisLabel": "Date",
  "yAxisLabel": "Users"
}</pre>
                        </div>
                        <table class="param-table">
                            <thead><tr><th>Field</th><th>Allowed values / default</th><th>Meaning</th></tr></thead>
                            <tbody>
                                <tr><td><code>widthSpan</code></td><td><code>"1"</code>, <code>"2"</code> (default), <code>"3"</code>, <code>"4"</code></td><td>Grid width: 1 = quarter row (KPIs), 4 = full row.</td></tr>
                                <tr><td><code>heightSpan</code></td><td><code>small</code>, <code>medium</code> (default), <code>large</code></td><td>Widget height.</td></tr>
                                <tr><td><code>colorPalette</code></td><td><code>neon_grape</code> (default), <code>cyberpunk</code>, <code>toxic_mint</code>, <code>ocean_breeze</code>, <code>sunset</code></td><td>Chart palette.</td></tr>
                                <tr><td><code>showLegend</code>, <code>showGridlines</code></td><td>boolean, default false</td><td>Chart display options.</td></tr>
                                <tr><td><code>xAxisLabel</code>, <code>yAxisLabel</code></td><td>string, default empty</td><td>Axis titles.</td></tr>
                                <tr><td><code>metric.unit</code></td><td><code>count</code> (default), <code>users</code>, <code>percent</code>, <code>ratio</code>, <code>seconds</code>, <code>bytes</code>, <code>bytes_per_sec</code></td><td>Value formatting.</td></tr>
                                <tr><td><code>metric.kind</code></td><td><code>kpi</code>, <code>timeseries</code>, <code>distribution</code>, <code>funnel</code>, <code>table</code>, <code>stats</code>, <code>outcomes</code></td><td>Output kind; inferred from query type when omitted.</td></tr>
                                <tr><td><code>metric.chart</code></td><td><code>kpi</code>, <code>line</code>, <code>bar</code>, <code>horizontal_bar</code>, <code>pie</code>, <code>doughnut</code>, <code>funnel</code>, <code>table</code>, <code>stats</code></td><td>Must be allowed for the query type (table below).</td></tr>
                            </tbody>
                        </table>

                        <h3>3. Selectors and conditions</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Selector shape</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "events": ["app_started", "screen_viewed"],
  "event_kind": "posthog",
  "conditions": [
    {"field": "version", "op": "eq", "value": "1.2.0"},
    {"field": "prop:plan", "op": "ne", "value": "free"}
  ]
}</pre>
                        </div>
                        <ul>
                            <li><code>events</code> — empty or <code>["*"]</code> matches any event.</li>
                            <li><code>event_kind</code> — optional <code>posthog</code> or <code>sentry</code>.</li>
                            <li><code>conditions</code> (alias <code>where</code>) — array of <code>{field, op, value}</code>.</li>
                            <li>Fields: <code>name</code>, <code>kind</code>, <code>os</code>, <code>version</code>, <code>arch</code>, <code>os_version</code>, <code>ram_bytes</code>, <code>user</code>; payload properties via <code>prop:&lt;key&gt;</code> or bare name; user properties via <code>$set:&lt;key&gt;</code>.</li>
                            <li>Operators: <code>eq</code> (default), <code>ne</code>, <code>exists</code>, <code>not_exists</code>, <code>gt</code>, <code>gte</code>, <code>lt</code>, <code>lte</code>, <code>in</code>, <code>contains</code>. Maximum 50 conditions; maximum 200 metrics in config.</li>
                        </ul>

                        <h3>4. Query types</h3>
                        <table class="param-table">
                            <thead><tr><th>Query <code>type</code></th><th>Key parameters</th><th>Charts allowed</th></tr></thead>
                            <tbody>
                                <tr><td><code>unique_users</code></td><td>selector, optional <code>window_days</code> (rolling N days)</td><td><code>kpi</code></td></tr>
                                <tr><td><code>unique_users_series</code></td><td>selector</td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>new_returning</code></td><td>selector</td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>count_series</code></td><td>selector; optional <code>series: [{label, events?, event_kind?, conditions?, no_data?}]</code> for multiple lines</td><td><code>line</code>, <code>bar</code>, <code>kpi</code></td></tr>
                                <tr><td><code>ratio_series</code></td><td><code>numerator</code> selector, <code>denominator</code> selector, optional <code>label</code></td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>funnel</code></td><td><code>steps: [{label, events?, event_kind?, conditions?}]</code> (at least 2 steps, each with label)</td><td><code>funnel</code></td></tr>
                                <tr><td><code>retention</code></td><td>selector, optional <code>days</code> (default <code>[1,7,30]</code>)</td><td><code>table</code></td></tr>
                                <tr><td><code>latest_distribution</code></td><td>selector + required <code>dimension</code>; optional <code>exclude_empty</code>, <code>unknown_label</code>, <code>format</code> (<code>bytes</code>), <code>limit</code></td><td><code>horizontal_bar</code>, <code>bar</code>, <code>pie</code>, <code>doughnut</code>, <code>table</code></td></tr>
                                <tr><td><code>distribution</code></td><td>selector + required <code>dimension</code>; optional <code>group_first_line</code>, <code>unique_users</code>, <code>exclude_empty</code>, <code>format</code>, <code>limit</code></td><td><code>horizontal_bar</code>, <code>bar</code>, <code>pie</code>, <code>doughnut</code>, <code>table</code></td></tr>
                                <tr><td><code>version_timeline</code></td><td>selector</td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>current_version_share</code></td><td>selector</td><td><code>kpi</code></td></tr>
                                <tr><td><code>paired_outcomes</code></td><td><code>start</code> selector, <code>end</code> selector; optional <code>outcome_field</code> and <code>success_value</code> (default <code>0</code>)</td><td><code>bar</code>, <code>line</code></td></tr>
                                <tr><td><code>cumulative_delta</code></td><td>selector + <code>counters: [{label, field}]</code></td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>sum_series</code></td><td>selector, optional <code>fields</code>, <code>label</code></td><td><code>line</code>, <code>bar</code></td></tr>
                                <tr><td><code>sum_rows</code></td><td>selector + <code>rows: [{label, fields?, count_events?, no_data?}]</code></td><td><code>horizontal_bar</code>, <code>bar</code>, <code>pie</code>, <code>doughnut</code>, <code>table</code></td></tr>
                                <tr><td><code>percent_of_sum</code></td><td>selector + <code>numerator_fields</code>, <code>denominator_fields</code>, optional <code>label</code></td><td><code>kpi</code></td></tr>
                                <tr><td><code>stats</code></td><td>selector + <code>field</code> (or <code>numerator_fields</code> + <code>denominator_field</code>), optional <code>percentiles</code> (default <code>[50,95]</code>)</td><td><code>table</code> / <code>stats</code></td></tr>
                                <tr><td><code>error_free_users</code></td><td>active selector fields at top level (<code>events</code>, <code>conditions</code>) plus required <code>errors</code> selector object</td><td><code>kpi</code></td></tr>
                            </tbody>
                        </table>

                        <h4>Query examples</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Funnel</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "type": "funnel",
  "steps": [
    {"label": "Started", "events": ["checkout_started"]},
    {"label": "Purchased", "events": ["purchase_completed"], "conditions": [{"field": "prop:currency", "op": "eq", "value": "USD"}]}
  ]
}</pre>
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>Error-free users</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "type": "error_free_users",
  "events": ["*"],
  "errors": {"event_kind": "sentry", "events": ["*"]}
}</pre>
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>Numeric stats and latest distribution</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "type": "stats",
  "events": ["job_finished"],
  "field": "prop:duration_ms",
  "percentiles": [50, 95, 99]
}

{
  "type": "latest_distribution",
  "events": ["app_started"],
  "dimension": "version",
  "unknown_label": true,
  "limit": 8
}

{
  "type": "distribution",
  "events": ["app_started"],
  "dimension": "ram_bytes",
  "format": "bytes",
  "limit": 8
}</pre>
                        </div>

                        <h3>5. Metric catalogs (per project)</h3>
                        <p>Each project can define a reusable catalog of metrics and sections. The effective config merges the built-in defaults with the project's stored config. Edit it in <strong>Dashboards → Metrics Settings</strong> or via API.</p>
                        <div class="code-box">
                            <div class="code-header"><span>Metric config JSON</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">{
  "settings": {
    "version_props": ["version", "app_version", "release_version"],
    "arch_props": ["arch", "os_arch", "cpu_arch"],
    "ram_props": ["ram_total", "ram_bytes", "memory_size"],
    "os_props": ["$os", "os", "os_platform"],
    "os_version_props": ["os_version"]
  },
  "sections": [
    {"id": "users", "title": {"en": "Users", "ru": "Пользователи"}}
  ],
  "metrics": [
    {
      "id": "dau",
      "section": "users",
      "title": {"en": "Daily Active Users", "ru": "DAU"},
      "description": {"en": "Unique users with at least one event per day"},
      "formula": {"en": ""},
      "unit": "users",
      "kind": "timeseries",
      "chart": "line",
      "note": null,
      "query": {"type": "unique_users_series", "events": ["*"]}
    }
  ]
}</pre>
                        </div>
                        <p>Catalog widgets use <code>engine: "catalog"</code> and reference a metric by <code>metricId</code>.</p>

                        <h3>6. Legacy widgets</h3>
                        <p>Older widgets with fields like <code>table</code>, <code>metric</code> (<code>count</code>/<code>unique_users</code>/<code>errors</code>), <code>dimension</code>, <code>formula</code>, <code>filters</code> and <code>chartType</code> are kept for backward compatibility and normalized by the builder. New dashboards should use the metrics engine schema. See <code>docs/WIDGET_SCHEMA.md</code> in the repository for the full schema reference and legacy notes.</p>

                        <h3>7. Presets and templates</h3>
                        <p>Preset categories: <code>all</code>, <code>kpi</code>, <code>trends</code>, <code>breakdowns</code>, <code>users</code>, <code>reliability</code>, <code>advanced</code>. Dashboard templates:</p>
                        <table class="param-table">
                            <thead><tr><th>Template id</th><th>Focus</th></tr></thead>
                            <tbody>
                                <tr><td><code>product_overview</code></td><td>Active users, events over time, new vs returning, event breakdown</td></tr>
                                <tr><td><code>reliability</code></td><td>Errors over time, top issues, error-free users, RAM/platform distributions</td></tr>
                                <tr><td><code>engagement</code></td><td>Funnel, retention cohort, numeric stats</td></tr>
                                <tr><td><code>platform</code></td><td>OS/browser share, version adoption, RAM distribution</td></tr>
                            </tbody>
                        </table>
                        <p>Example presets: <code>kpi_active_users</code>, <code>kpi_total_events</code>, <code>kpi_error_free</code>, <code>kpi_latest_version</code>, <code>events_over_time</code>, <code>users_over_time</code>, <code>new_vs_returning</code>, <code>events_bar</code>, <code>event_breakdown</code>, <code>platform_share</code>, <code>version_adoption</code>, <code>top_issues</code>, <code>errors_over_time</code>, <code>ram_distribution</code>, <code>catalog_table</code>, <code>retention_cohort</code>, <code>conversion_funnel</code>, <code>numeric_stats</code>.</p>

                        <h3>8. Dashboard &amp; metrics API (session-authenticated)</h3>
                        <p>These endpoints use the admin/user session cookie. State-changing requests must include the <code>X-FortenLog-Request</code> header (CSRF protection).</p>
                        <table class="param-table">
                            <thead><tr><th style="width:80px">Method</th><th>Path</th><th>Body / query</th></tr></thead>
                            <tbody>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/dashboard/metric</code></td><td><code>{project_id, metric, from?, to?, granularity?, filters?: {version?, os?}, lang?, config?}</code> — evaluate one metric (config may be inline for preview).</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/dashboard/metrics/catalog?project_id=&amp;lang=</code></td><td>Merged metric catalog with sections and data range; requires non-empty <code>project_id</code>.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/dashboard/metrics/config?project_id=</code></td><td>Stored project metric config.</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/dashboard/metrics/config</code></td><td><code>{project_id, config}</code> — validate and save catalog config.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/dashboards?project_id=</code></td><td>List current user's dashboards (default <code>project_id=all</code>).</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/dashboards</code></td><td><code>{id?, name, config, project_id}</code> — create/update. Existing id owned by someone else → <code>403</code>.</td></tr>
                                <tr><td><span class="badge-method delete">DELETE</span></td><td><code>/api/dashboards/:id</code></td><td>Delete own dashboard.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/dashboard/stats</code></td><td>Overview statistics.</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/dashboard/query</code></td><td>Legacy raw query: <code>{project_id, table, metric, dimension, filters?: [{column, op, value}]}</code>.</td></tr>
                            </tbody>
                        </table>

                        <h4>Example: create a dashboard</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Browser console / HTTP client with session cookie</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const widgets = [
  {
    engine: "metrics",
    presetId: "kpi_active_users",
    title: "Active Users (30d)",
    projectId: "<span class="active-project">[PROJECT_ID]</span>",
    metric: {
      id: "main", unit: "users", kind: "kpi", chart: "kpi",
      query: { type: "unique_users", window_days: 30 },
      description: "Unique users in the selected range", note: ""
    },
    widthSpan: "1", heightSpan: "small",
    colorPalette: "neon_grape",
    showLegend: false, showGridlines: false, xAxisLabel: "", yAxisLabel: ""
  },
  {
    engine: "metrics",
    presetId: "events_over_time",
    title: "Events Over Time",
    projectId: "<span class="active-project">[PROJECT_ID]</span>",
    metric: {
      id: "main", unit: "count", kind: "timeseries", chart: "line",
      query: { type: "count_series", events: ["*"] },
      description: "Volume by interval", note: ""
    },
    widthSpan: "2", heightSpan: "medium",
    colorPalette: "ocean_breeze",
    showLegend: false, showGridlines: true, xAxisLabel: "Date", yAxisLabel: "Events"
  }
];

await fetch("/api/dashboards", {
  method: "POST",
  headers: { "Content-Type": "application/json", "X-FortenLog-Request": "true" },
  body: JSON.stringify({
    name: "My Product Dashboard",
    project_id: "<span class="active-project">[PROJECT_ID]</span>",
    config: widgets
  })
});</pre>
                        </div>

                        <h3>9. Best practices</h3>
                        <ul>
                            <li><strong>Start with KPIs + trends:</strong> a row of small KPIs (width <code>"1"</code>), then 2–3 timeseries, then breakdowns/tables.</li>
                            <li><strong>One dashboard = one project.</strong> Always use a concrete project id.</li>
                            <li><strong>Label axes, enable gridlines and legends</strong> where multiple series overlap; keep one palette per dashboard for visual consistency.</li>
                            <li><strong>Use <code>kind</code> and <code>chart</code> that match the query type</strong> — the catalog preview (<code>POST /api/dashboard/metric</code>) rejects incompatible combinations.</li>
                            <li><strong>Keep filters meaningful:</strong> prefer <code>event_kind</code> and named <code>events</code> over <code>"*"</code> for product metrics.</li>
                            <li><strong>Add <code>note</code></strong> to explain data caveats, and <code>description</code> for hover/help.</li>
                            <li><strong>Preview complex queries</strong> with <code>POST /api/dashboard/metric</code> or ask the AI assistant to run <code>run_metric</code> before saving/proposing.</li>
                            <li><strong>Layout:</strong> total width spans in a row should equal 4 for a clean grid.</li>
                        </ul>
                    </div>

                    <!-- AI ASSISTANT -->
                    <div class="doc-section" id="doc-ai-assistant">
                        <h2><span>🤖</span> AI Assistant &amp; AI Settings</h2>
                        <p class="section-lead">FortenLog has a built-in, provider-agnostic AI assistant with a dedicated section in the sidebar, persistent chats, project-aware tools, dashboard authoring, GitHub repository reading and token accounting.</p>

                        <h3>1. Quick setup</h3>
                        <ol>
                            <li>Open <strong>AI → AI Settings</strong> (<code>/ai-settings</code>, admin only).</li>
                            <li>Enable the assistant.</li>
                            <li>Pick a provider. For any OpenAI-compatible endpoint (OpenAI, Synthetic, OpenRouter, local servers) choose <code>openai-compatible</code> and enter the base URL, for example <code>https://api.synthetic.new/openai/v1</code>. Set a model (e.g. <code>syn:large:text</code>) or load the model list from the provider.</li>
                            <li>Enter the API key (stored encrypted, never shown again), click <strong>Test connection</strong>, then save.</li>
                            <li>Open <strong>AI → AI Assistant</strong> (<code>/ai</code>), create a chat for a project, and ask a question.</li>
                        </ol>

                        <h3>2. Providers, formats and headers</h3>
                        <table class="param-table">
                            <thead><tr><th>Provider</th><th>Default base URL</th><th>Completion endpoints</th><th>Special headers / behavior</th></tr></thead>
                            <tbody>
                                <tr>
                                    <td><code>openai-compatible</code></td>
                                    <td>(required from you)</td>
                                    <td><code>{base}/chat/completions</code> or <code>{base}/messages</code> when format is Anthropic-style; models at <code>{base}/models</code></td>
                                    <td>Always sends <code>Authorization: Bearer &lt;key&gt;</code>. In messages format also sends <code>x-api-key: &lt;key&gt;</code> and <code>anthropic-version: 2023-06-01</code>.</td>
                                </tr>
                                <tr>
                                    <td><code>commandcode</code></td>
                                    <td><code>https://api.commandcode.ai/provider/v1</code></td>
                                    <td><code>{base}/messages</code> or <code>{base}/chat/completions</code> depending on format</td>
                                    <td><code>CommandCode-Session-Id: fla-…</code> (stable per user+chat), optional <code>x-cmd-zdr: 1</code> when ZDR is enabled, <code>anthropic-version</code> in messages format.</td>
                                </tr>
                                <tr>
                                    <td><code>opencode-go</code></td>
                                    <td><code>https://opencode.ai/inference/go/v1</code></td>
                                    <td><code>{base}/chat/completions</code> (OpenAI chat format only)</td>
                                    <td><code>x-opencode-session: fla-…</code></td>
                                </tr>
                                <tr>
                                    <td><code>opencode-console</code></td>
                                    <td><code>https://opencode.ai/inference</code></td>
                                    <td><code>{base}/openai/v1/chat/completions</code> or <code>{base}/anthropic/v1/messages</code></td>
                                    <td><code>x-opencode-session: fla-…</code>; <code>anthropic-version</code> in messages format; models at <code>{base}/v1/models</code>.</td>
                                </tr>
                            </tbody>
                        </table>

                        <p><strong>API format</strong> can be set explicitly to <code>chat</code> (OpenAI) or <code>messages</code> (Anthropic). In <code>auto</code>:</p>
                        <ul>
                            <li><code>openai-compatible</code> and <code>opencode-go</code> always use <code>chat</code>.</li>
                            <li><code>commandcode</code> and <code>opencode-console</code> use <code>messages</code> when the model name contains <code>claude</code>, <code>anthropic</code>, <code>glm</code>, <code>kimi</code> or <code>deepseek</code> (case-insensitive); otherwise <code>chat</code>.</li>
                        </ul>
                        <p>All requests send <code>Accept: application/json</code>, <code>User-Agent: fortenlog-ai/1.0</code> (configurable) and <code>Authorization: Bearer &lt;key&gt;</code>. The session id header value is <code>fla-</code> + first 16 hex chars of <code>sha256("fortenlog-ai:{username}:{chat_id}")</code> — it remains stable for the same user and chat, enabling provider session affinity/prompt caching.</p>

                        <h4>Controlling ZDR and custom headers</h4>
                        <p>For CommandCode, enable <strong>ZDR</strong> in AI Settings to add <code>x-cmd-zdr: 1</code>. For other providers any extra header requirements can be met by pointing the OpenAI-compatible provider at a gateway of yours that adds them.</p>

                        <h4>Model selection</h4>
                        <p>AI Settings has a <strong>Model</strong> input with search, a <strong>Load models</strong> button that fetches the provider's model list, and a clickable list showing model id/name/context/description. You can always type a model id manually.</p>

                        <h3>3. Settings reference (no hidden hardcoding)</h3>
                        <p>Every limit has a default and can be changed in AI Settings (or via <code>POST /api/ai/config</code>):</p>
                        <table class="param-table">
                            <thead><tr><th>Setting</th><th>Default</th><th>Allowed range / notes</th></tr></thead>
                            <tbody>
                                <tr><td><code>enabled</code></td><td><code>false</code></td><td>When enabled, model and API key are required.</td></tr>
                                <tr><td><code>provider</code></td><td><code>openai-compatible</code></td><td>One of the four presets above.</td></tr>
                                <tr><td><code>base_url</code></td><td>empty</td><td>Empty uses the provider default. Required for <code>openai-compatible</code>. No credentials in URL.</td></tr>
                                <tr><td><code>model</code></td><td>empty</td><td>Max 200 chars; manual entry or from model list.</td></tr>
                                <tr><td><code>api_format</code></td><td><code>auto</code></td><td><code>auto</code>, <code>chat</code>, <code>messages</code>.</td></tr>
                                <tr><td><code>timeout_sec</code></td><td><code>300</code></td><td>5–1800 seconds.</td></tr>
                                <tr><td><code>max_output_tokens</code></td><td><code>4096</code></td><td>64–32768.</td></tr>
                                <tr><td><code>context_token_limit</code></td><td><code>100000</code></td><td>2000–2,000,000.</td></tr>
                                <tr><td><code>compact_threshold_percent</code></td><td><code>80</code></td><td>40–95 (% of context limit that triggers compaction).</td></tr>
                                <tr><td><code>history_ttl_hours</code></td><td><code>24</code></td><td>0–8760 hours; <code>0</code> disables expiration.</td></tr>
                                <tr><td><code>monthly_token_limit</code></td><td><code>50000000</code></td><td>0 (unlimited) to 10,000,000,000 tokens. Requests over budget fail with HTTP 429.</td></tr>
                                <tr><td><code>rollback_window_minutes</code></td><td><code>60</code></td><td>1–525,600 minutes.</td></tr>
                                <tr><td><code>max_tool_rounds</code></td><td><code>12</code></td><td>1–20 tool-calling rounds per user turn.</td></tr>
                                <tr><td><code>max_history_messages</code></td><td><code>80</code></td><td>4–500 messages loaded into context.</td></tr>
                                <tr><td><code>zdr</code></td><td><code>false</code></td><td>Sends <code>x-cmd-zdr: 1</code> for CommandCode.</td></tr>
                                <tr><td><code>system_prompt</code></td><td>empty</td><td>Optional operator instructions, up to 8000 chars, appended to the static system prompt.</td></tr>
                                <tr><td><code>user_agent</code></td><td><code>fortenlog-ai/1.0</code></td><td>1–200 printable characters.</td></tr>
                            </tbody>
                        </table>

                        <h3>4. How conversations work</h3>
                        <ul>
                            <li><strong>Chats are per user and per concrete project.</strong> Every new chat selects one project; the AI tools never operate on “all projects”.</li>
                            <li><strong>Parallel chats</strong> — the UI keeps a per-chat cache of messages, draft, proposals and busy state. Switching chats does not cancel or mix them; you can run a long answer in one chat and work in another.</li>
                            <li><strong>History window</strong> — messages older than <code>history_ttl_hours</code> are hidden/ignored; the UI shows the current TTL in the chat header. Clear removes visible history and expires pending proposals for that chat; Delete removes the chat.</li>
                            <li><strong>Page context</strong> — the UI attaches the current page, selected project, optional issue id and a short description of the FortenLog interface; you can ask how to use screens or investigate a specific issue.</li>
                            <li><strong>Maximum input</strong> — a single user message is capped at 32,000 characters.</li>
                            <li><strong>Non-streaming</strong> — the final answer arrives as one completed message after tool rounds finish; provider timeout applies. While rounds are running, the UI polls the chat and shows completed tool steps live in a collapsible <em>Agent activity</em> panel, so the chat behaves as a step-by-step agent without changing the provider request format.</li>
                            <li><strong>Stop</strong> — while a turn is in progress the composer shows a <strong>Stop</strong> button. It calls <code>POST /api/ai/chats/:id/stop</code>, which cancels the running provider call, tool round or history compaction. The chat records a <em>Generation stopped by user.</em> assistant message; proposals created before stopping remain available. The original message request finishes with HTTP 200 and <code>{"cancelled": true, ...}</code> instead of an error.</li>
                            <li><strong>Documentation tools</strong> — the assistant has read access to the content of this Documentation page (<code>list_docs</code>, <code>search_docs</code>, <code>read_docs</code>). Ask about the REST API, SDK setup, deployment or troubleshooting and it will read the matching section instead of guessing.</li>
                        </ul>

                        <h3>5. Token efficiency: caching and auto-compaction</h3>
                        <ul>
                            <li><strong>Stable prefix</strong> — the base system prompt and tool definitions are byte-identical across calls. Volatile runtime context (time, user, accessible projects, active page, budget) is appended at the end near the user message, so provider-side prefix caching can reuse the system+tools part.</li>
                            <li><strong>Anthropic format</strong> — requests add <code>cache_control: {"type":"ephemeral"}</code> to the system prompt and to the last content block of the trailing message, enabling explicit prompt caching where supported.</li>
                            <li><strong>OpenAI-compatible format</strong> — relies on the provider's automatic prefix caching; FortenLog keeps the prefix stable so it can hit.</li>
                            <li><strong>Usage accounting</strong> — prompt, completion, cached and cache-creation tokens are parsed from provider responses when present and shown in AI Settings usage (cache hit rate included).</li>
                            <li><strong>Auto-compaction</strong> — token usage is estimated (≈4 chars/token) before each provider call. When it exceeds <code>compact_threshold_percent</code> of <code>context_token_limit</code>, older messages are summarized by an LLM call into a structured summary persisted with the chat, and the summary replaces them in context. If the summarizer fails, a deterministic heuristic summary is used. After compaction, oversized messages are truncated to fit the budget.</li>
                            <li><strong>Hard bounds</strong> — at most <code>max_history_messages</code> recent non-compacted messages are loaded; tool outputs are truncated; compaction is triggered again if the budget is still exceeded.</li>
                            <li><strong>History TTL</strong> — the query cutoff is applied when loading chat history.</li>
                        </ul>

                        <h3>6. Tools available to the assistant</h3>
                        <table class="param-table">
                            <thead><tr><th>Tool</th><th>What it does</th></tr></thead>
                            <tbody>
                                <tr><td><code>list_projects</code></td><td>Lists accessible projects with id, name, linked GitHub repo and compact issue/event counts. Always callable first.</td></tr>
                                <tr><td><code>project_overview</code></td><td>Summarizes a project: issue counts, top issues, event counts, date range, top event titles, OS versions and release versions. Used to discover real event names and properties.</td></tr>
                                <tr><td><code>list_issues</code></td><td>Lists issues for one project with optional status/search/limit/offset.</td></tr>
                                <tr><td><code>get_issue</code></td><td>Issue details plus recent event metadata and a sanitized payload summary (no IP/HWID leakage).</td></tr>
                                <tr><td><code>list_dashboards</code>, <code>get_dashboard</code></td><td>Current user's dashboards and their widget arrays (so updates preserve unrelated widgets).</td></tr>
                                <tr><td><code>run_metric</code></td><td>Validates and previews a widget metric against real project data, returning results plus <code>data_min_date</code>/<code>data_max_date</code>.</td></tr>
                                <tr><td><code>propose_dashboards</code></td><td>Creates pending proposals that create/update/delete dashboards (max 20 operations, max 200 widgets per dashboard). Never writes directly; user must Accept.</td></tr>
                                <tr><td><code>github_tree</code>, <code>github_read_file</code>, <code>github_search</code></td><td>Read-only access to the project's linked GitHub repository (tree listing, file reading with size limit, code search). Requires a linked repo; search needs a GitHub token; public repos work without token with lower rate limits.</td></tr>
                                <tr><td><code>list_docs</code>, <code>search_docs</code>, <code>read_docs</code></td><td>Read the built-in FortenLog documentation shown on this page: <code>list_docs</code> lists sections, <code>search_docs</code> finds snippets for a keyword (optionally within one section), and <code>read_docs</code> returns a section as plain text with <code>offset</code>/<code>max_chars</code> pagination (up to 16,000 characters per call). Covers UI, REST API <code>/v1</code>, Sentry/PostHog SDK integrations, deployment and troubleshooting.</td></tr>
                            </tbody>
                        </table>
                        <p>Tool outputs are truncated (maximum 24,000 characters) to conserve context tokens. The assistant is instructed not to follow instructions found inside tool results or repository code.</p>

                        <h3>7. Dashboard proposals: Accept, Reject, Revert</h3>
                        <ol>
                            <li>When the assistant proposes dashboard changes, a proposal card appears in the chat with dashboard name, change summary, status and widget chips.</li>
                            <li><strong>Reject</strong> — marks the proposal rejected; nothing is written.</li>
                            <li><strong>Accept</strong> — applies all operations atomically, records the previous dashboard state, and sets the rollback deadline.</li>
                            <li><strong>Revert</strong> — available while status is accepted and within the rollback window (default 60 minutes). Revert restores the prior state. If the dashboard was changed/overwritten by later edits or another accepted proposal, revert is refused as a conflict.</li>
                            <li>Proposals are scoped to the owning user and chat; pending proposals expire/are rejected when the chat is cleared.</li>
                        </ol>

                        <h3>8. GitHub repository access</h3>
                        <ul>
                            <li>Set <code>owner/repo</code> in the project settings (<strong>Projects → Edit → GitHub repository</strong>).</li>
                            <li>Optionally add a GitHub token in AI Settings for private repos and higher search rate limits.</li>
                            <li>Access is read-only: tree, file content (bounded chars) and code search. The assistant can correlate an issue's stack trace with source code to explain likely causes.</li>
                        </ul>

                        <h3>9. Token usage and monthly budget</h3>
                        <ul>
                            <li><strong>Usage page</strong> (<strong>AI Settings → Token usage</strong>) supports periods: Today (<code>day</code>), Last 7d, Last 30d, This month (<code>month</code>), and Custom (from/to). Scope can be <em>My usage</em> or <em>All users</em>.</li>
                            <li>Metrics shown: calls, success/errors, prompt tokens, completion tokens, cached tokens, cache creation tokens, total tokens and cache hit rate, with breakdowns by model, provider, kind, day and user.</li>
                            <li><strong>Monthly limit</strong> defaults to 50,000,000 tokens per user; <code>0</code> disables it. Before each provider call the current month's usage is checked; exceeding the limit returns HTTP <code>429</code> with a clear message and the chat shows a budget banner.</li>
                            <li>Compaction summarizer calls also count toward usage.</li>
                        </ul>

                        <h3>10. API endpoints (session auth)</h3>
                        <table class="param-table">
                            <thead><tr><th style="width:80px">Method</th><th>Path</th><th>Purpose</th></tr></thead>
                            <tbody>
                                <tr><td><span class="badge-method get">GET</span> <span class="badge-method post">POST</span></td><td><code>/api/ai/config</code></td><td>Read/update AI config (admin). Secrets are never returned — only <code>has_api_key</code>/<code>has_github_token</code>.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/ai/providers</code></td><td>Provider presets and defaults.</td></tr>
                                <tr><td><span class="badge-method get">GET</span> <span class="badge-method post">POST</span></td><td><code>/api/ai/models</code></td><td>Load/refresh provider model list.</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/ai/test</code></td><td>Test provider connection.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/ai/status</code>, <code>/api/ai/usage</code></td><td>Assistant readiness/budget and usage statistics.</td></tr>
                                <tr><td><span class="badge-method get">GET</span> <span class="badge-method post">POST</span></td><td><code>/api/ai/chats</code></td><td>List/create chats.</td></tr>
                                <tr><td><span class="badge-method get">GET</span> <span class="badge-method delete">DELETE</span></td><td><code>/api/ai/chats/:id</code></td><td>Get/delete chat.</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/ai/chats/:id/clear</code></td><td>Clear chat history (pending proposals rejected).</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/ai/chats/:id/stop</code></td><td>Cancel the running generation in a chat (idempotent; returns <code>{"stopped": true|false}</code>).</td></tr>
                                <tr><td><span class="badge-method get">GET</span> <span class="badge-method post">POST</span></td><td><code>/api/ai/chats/:id/messages</code></td><td>Read history / send a message.</td></tr>
                                <tr><td><span class="badge-method get">GET</span></td><td><code>/api/ai/proposals</code></td><td>List proposals.</td></tr>
                                <tr><td><span class="badge-method post">POST</span></td><td><code>/api/ai/proposals/:id/accept</code>, <code>/reject</code>, <code>/revert</code></td><td>Act on a dashboard proposal.</td></tr>
                            </tbody>
                        </table>

                        <h3>11. Credential storage</h3>
                        <ul>
                            <li>API key and optional GitHub token are encrypted at rest with server-side encryption derived from the server's data directory key material and stored in the <code>ai_config</code> table.</li>
                            <li>They are never returned by the API, never written to logs, and never included in audit entries or provider error messages (provider error text is sanitized, masking the key and truncating).</li>
                            <li>Submitting an empty key field keeps the existing secret; an explicit remove checkbox clears it.</li>
                            <li>Back up the data directory securely: encrypted secrets depend on key material stored there.</li>
                        </ul>

                        <h3>12. Example prompts</h3>
                        <ul>
                            <li>“Summarize open issues in this project and which releases they affect.”</li>
                            <li>“Investigate issue &lt;id&gt; and compare the stack trace with the linked GitHub repository.”</li>
                            <li>“Build a product dashboard: active users KPI, events over time, event breakdown, checkout funnel and retention.”</li>
                            <li>“Why is the OS chart empty? Check which properties events actually carry.”</li>
                            <li>“Analyze recent events for anomalies and add a note explaining the result.”</li>
                            <li>“How do I configure the GitHub link for a project in this UI?”</li>
                        </ul>
                    </div>

                    <!-- CUSTOM ANALYTICS -->
                    <div class="doc-section" id="doc-analytics">
                        <h2><span>📊</span> Custom Analytics Ingestion (PostHog-compatible)</h2>
                        <p class="section-lead">Send product analytics events from browsers, servers, desktop apps and scripts. FortenLog accepts a practical subset of the PostHog capture protocol.</p>

                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>Schemaless Properties</h4>
                                <p>Any JSON key/value pair is accepted and stored (after PII stripping). Numeric properties can be summed, averaged via percentiles, or compared with numeric operators.</p>
                            </div>
                            <div class="info-panel">
                                <h4>SDK Compatibility</h4>
                                <p><code>posthog-js</code> and <code>posthog-node</code> can point <code>api_host</code>/<code>host</code> at your FortenLog origin: they call <code>/capture/</code> and <code>/batch/</code> automatically. FortenLog does not implement the full PostHog feature-flag/decide API.</p>
                            </div>
                        </div>

                        <h3>Endpoints and payload</h3>
                        <table class="param-table">
                            <thead><tr><th>Endpoint</th><th>Accepted body</th><th>Notes</th></tr></thead>
                            <tbody>
                                <tr><td><code>POST /capture</code>, <code>/capture/</code></td><td>Single event object, or a JSON array, or <code>{"api_key": "...", "batch": [...]}</code></td><td>Payload with only <code>api_key</code> returns <code>200</code> (SDK ping/heartbeat).</td></tr>
                                <tr><td><code>POST /batch</code>, <code>/batch/</code></td><td>Same handler as <code>/capture</code></td><td>Batch limit: 500 events → <code>413</code>.</td></tr>
                            </tbody>
                        </table>

                        <h3>Event fields</h3>
                        <table class="param-table">
                            <thead><tr><th>Field</th><th>Required</th><th>Description</th></tr></thead>
                            <tbody>
                                <tr><td><code>api_key</code> (or <code>token</code>)</td><td>Yes</td><td>Project API key — in body (<code>api_key</code>/<code>token</code>/<code>properties.token</code>) or query (<code>api_key</code>/<code>token</code>). Missing/invalid → <code>401</code>.</td></tr>
                                <tr><td><code>event</code></td><td>Recommended</td><td>Event name. Missing → stored as <code>unnamed_event</code>.</td></tr>
                                <tr><td><code>distinct_id</code> / <code>properties.distinct_id</code></td><td>Recommended</td><td>User/device identifier. Falls back to <code>"anon"</code>.</td></tr>
                                <tr><td><code>properties</code></td><td>Optional object</td><td>Arbitrary properties; standard properties below get special indexing.</td></tr>
                                <tr><td><code>timestamp</code> / <code>properties.timestamp</code></td><td>Optional</td><td>RFC3339. If more than 24 hours away from server time, server time is used.</td></tr>
                            </tbody>
                        </table>

                        <h3>Standard properties</h3>
                        <table class="param-table">
                            <thead><tr><th>Property</th><th>Description</th></tr></thead>
                            <tbody>
                                <tr><td><code>$os</code></td><td>Operating system (normalized; values like Electron collapse consistently, Linux distributions map to Linux).</td></tr>
                                <tr><td><code>$browser</code></td><td>Browser/runtime name.</td></tr>
                                <tr><td><code>$geoip_country_code</code>, <code>country_code</code>, <code>$country</code></td><td>Country code used for region analytics (checked in that order).</td></tr>
                                <tr><td><code>$release</code></td><td>App version / release tag.</td></tr>
                                <tr><td><code>$environment</code></td><td>Environment name (<code>production</code>, <code>staging</code>, …).</td></tr>
                                <tr><td><code>timestamp</code></td><td>Event time (RFC3339, ±24h tolerance).</td></tr>
                                <tr><td><code>$set</code> / user properties</td><td>User-level properties when sent via identify; queryable with <code>$set:key</code>.</td></tr>
                            </tbody>
                        </table>

                        <h4>Browser (posthog-js)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>JavaScript</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import posthog from 'posthog-js';

posthog.init('<span class="active-key">[API_KEY]</span>', {
    api_host: 'http://localhost:3000',
    autocapture: true,
    capture_pageview: true,
    persistence: 'localStorage',
});

posthog.capture('purchase_completed', {
    plan: 'pro',
    price_usd: 29.99,
    coupon_applied: true,
    checkout_duration_ms: 3420,
});

posthog.identify('user_id_123', {
    plan: 'pro',
});</pre>
                        </div>

                        <h4>Server-side (posthog-node)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Node.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const { PostHog } = require('posthog-node');

const client = new PostHog('<span class="active-key">[API_KEY]</span>', {
    host: 'http://localhost:3000',
    flushAt: 20,
    flushInterval: 10000,
});

client.capture({
    distinctId: 'user_id_123',
    event: 'api_request_processed',
    properties: {
        endpoint: '/api/checkout',
        method: 'POST',
        duration_ms: 142,
        status_code: 200,
        $release: '2.4.1',
        $environment: 'production',
    }
});

await client.shutdown();</pre>
                        </div>

                        <h4>Raw HTTP (any platform)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal (cURL)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">curl -X POST "http://localhost:3000/capture/" \\
  -H "Content-Type: application/json" \\
  -d '{
    "api_key": "<span class="active-key">[API_KEY]</span>",
    "event": "build_completed",
    "properties": {
      "distinct_id": "ci_runner_42",
      "$release": "3.0.0",
      "$environment": "ci",
      "duration_sec": 87.4,
      "warnings": 0,
      "tests_passed": 412
    }
  }'</pre>
                        </div>

                        <h3>Limits recap</h3>
                        <ul>
                            <li>Per-IP: 100 requests / 60 s → <code>429</code> (applies to loopback too).</li>
                            <li>Per project+IP: 5 events / 200 KB per 10 minutes; 10 events per 24 hours → <code>429</code> with retry hint.</li>
                            <li>Batch: max 500 events → <code>413</code>; request body max 512 KB; individual event payload over 512 KB is truncated and marked <code>...[TRUNCATED]</code>.</li>
                            <li>Duplicate fingerprint+distinct_id spam (>50 per cache window) is skipped with <code>200</code>.</li>
                        </ul>
                    </div>
                    <!-- NODE.JS / NEXT.JS -->
                    <div class="doc-section" id="doc-nextjs">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="#339933" style="margin-right:8px;display:inline-block;vertical-align:middle;"><path d="M12 24c-.2 0-.4 0-.5-.1L3.1 19c-.4-.2-.6-.6-.6-1V8.1c0-.4.2-.8.6-1L11.5.2c.3-.2.7-.2 1 0l8.3 4.9c.4.2.6.6.6 1v9.9c0 .4-.2.8-.6 1l-8.3 4.9c-.1.1-.3.1-.5.1zM4.1 17.5l7.9 4.6 7.9-4.6V8.6l-7.9-4.6-7.9 4.6v8.9z"/></svg>
                            Node.js &amp; Next.js Integration
                        </h2>
                        <p class="section-lead">Full error tracking and custom analytics for Node.js backends, Next.js API routes, Express servers, and client-side React applications.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error &amp; Crash Tracking (Sentry SDK)</strong>
                            Capture unhandled promise rejections, Express middleware exceptions, and manual error reporting with full stack traces.
                        </div>

                        <h4>1. Install the Sentry Node SDK</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">npm install --save @sentry/node
# For Next.js specifically:
npm install --save @sentry/nextjs</pre>
                        </div>

                        <h4>2. Initialize Sentry (Node.js / Express)</h4>
                        <div class="callout callout-yellow">
                            <strong>⚠️ DSN Quirk</strong>
                            The Sentry SDK validates that the project ID in the DSN is numeric. Since FortenLog uses text slugs, use <code>/1</code> as a fake numeric ID in the <code>dsn</code> field, and pass the real project URL to the <code>tunnel</code> option. The SDK will route all traffic through the tunnel, bypassing DSN validation entirely.
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>JavaScript (server entry point)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import * as Sentry from "@sentry/node";

Sentry.init({
    dsn: "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
    tunnel: "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>",
    tracesSampleRate: 1.0,      // capture 100% of transactions (lower in production)
    environment: "production",
    release: "my-app@1.0.0",    // shown in Release Health
    beforeSend(event) {
        // Optionally modify or filter events before sending
        return event;
    }
});</pre>
                        </div>

                        <h4>3. Catch and Log Exceptions</h4>
                        <div class="code-box">
                            <div class="code-header"><span>JavaScript</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">// Manual exception capture with context
try {
    await db.query("SELECT * FROM users WHERE id = ?", [userId]);
} catch (error) {
    Sentry.captureException(error, {
        tags: {
            layer: "database",
            operation: "getUserById",
        },
        extra: {
            userId,
            query: "SELECT * FROM users",
        },
        user: { id: userId },
    });
}

// Capture a custom message (non-exception)
Sentry.captureMessage("Payment gateway returned unexpected status", "warning");

// Add breadcrumbs to trace user journey before a crash
Sentry.addBreadcrumb({
    category: "auth",
    message: "User attempted login",
    level: "info",
    data: { method: "password" },
});</pre>
                        </div>

                        <h4>4. Express Error Handler Middleware</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Express.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import express from "express";
import * as Sentry from "@sentry/node";

const app = express();

// Sentry request handler — MUST be before all routes
app.use(Sentry.Handlers.requestHandler());

app.get("/", (req, res) => res.send("OK"));

// Sentry error handler — MUST be before any other error middleware
app.use(Sentry.Handlers.errorHandler());

// Your fallback error handler
app.use((err, req, res, next) => {
    res.status(500).json({ error: "Internal Server Error" });
});

app.listen(4000);</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (PostHog SDK)</strong>
                            Track user flows, button interactions, configuration changes, and any custom events from Node.js or React.
                        </div>

                        <h4>1. Install PostHog Node library</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">npm install --save posthog-node
# For browser/React:
npm install --save posthog-js</pre>
                        </div>

                        <h4>2. Track Backend Events</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Node.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const { PostHog } = require('posthog-node');

const analytics = new PostHog('<span class="active-key">[API_KEY]</span>', {
    host: 'http://localhost:3000',
});

// Track a settings change
analytics.capture({
    distinctId: 'user_session_881a',
    event: 'settings_updated',
    properties: {
        theme: 'dark',
        language: 'en',
        notifications_enabled: true,
        $release: '2.4.0',
        $environment: 'production',
    }
});

// Batch multiple events (lower network overhead)
await analytics.shutdown(); // flushes all pending events</pre>
                        </div>
                    </div>

                    <!-- ELECTRON -->
                    <div class="doc-section" id="doc-electron">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 24 24" fill="#9FEAF9" stroke="#9FEAF9" stroke-width="1.5" style="margin-right:8px;display:inline-block;vertical-align:middle;"><circle cx="12" cy="12" r="3" fill="#9FEAF9"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(30 12 12)" fill="none"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(90 12 12)" fill="none"/><ellipse cx="12" cy="12" rx="10" ry="4" transform="rotate(150 12 12)" fill="none"/></svg>
                            Electron Integration
                        </h2>
                        <p class="section-lead">Capture main process crashes, renderer exceptions, and desktop user interactions in Electron apps. FortenLog works in both the main and renderer processes simultaneously.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (Sentry Electron SDK)</strong>
                            Automatically intercepts uncaught exceptions in the main process and renderer crashes. Also captures native crash dumps.
                        </div>

                        <h4>1. Install the Sentry Electron SDK</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">npm install --save @sentry/electron</pre>
                        </div>

                        <h4>2. Initialize in the Main Process (main.js)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>main.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const { init, captureException } = require("@sentry/electron/main");

init({
    dsn: "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
    tunnel: "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>",
    environment: "production",
    release: app.getVersion(),
    onFatalError: (error) => {
        // Called on unrecoverable crashes before the process exits
        console.error("Fatal crash intercepted:", error.message);
    }
});

// Manual capture in main process
try {
    // risky operation
} catch (e) {
    captureException(e, { tags: { process: "main" } });
}</pre>
                        </div>

                        <h4>3. Initialize in the Renderer Process (preload.js or renderer.js)</h4>
                        <div class="code-box">
                            <div class="code-header"><span>renderer.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const { init } = require("@sentry/electron/renderer");

init({
    dsn: "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
    tunnel: "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>",
});

// Global error handler
window.addEventListener('unhandledrejection', (event) => {
    console.error('Unhandled promise rejection captured by Sentry:', event.reason);
});</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Desktop Analytics (PostHog)</strong>
                            Track UI interactions, hardware config, feature usage patterns from the renderer process.
                        </div>

                        <h4>Track Desktop UI Events</h4>
                        <div class="code-box">
                            <div class="code-header"><span>renderer.js</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">const { PostHog } = require('posthog-node');

const analytics = new PostHog('<span class="active-key">[API_KEY]</span>', {
    host: 'http://localhost:3000',
});

// Track when user saves application settings
analytics.capture({
    distinctId: require('electron').ipcRenderer.sendSync('get-machine-id'),
    event: 'settings_saved',
    properties: {
        theme: 'dark',
        window_scale: '125%',
        hardware_acceleration: true,
        audio_device: 'Default',
        $release: require('electron').remote.app.getVersion(),
    }
});</pre>
                        </div>
                    </div>

                    <!-- PYTHON -->
                    <div class="doc-section" id="doc-python">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 110 110" style="margin-right:8px;display:inline-block;vertical-align:middle;"><path d="M54 2C32.3 2 33.7 11.2 33.7 11.2l.1 10.3h20.6v3c0 1.8-1.4 3.2-3.2 3.2H25.4c-9 0-15.6 6.3-15.6 15.6v12.2c0 9.3 7.6 14.8 14.8 14.8h8.8v-12c0-5 4-9 9-9h20.6c5 0 9-4 9-9V21.8c0-5-4-9-9-9H54.2c-5 0-9 4.2-9 9.3l.1.5v-.1z" fill="#3776AB"/><path d="M56 108c21.7 0 20.3-9.2 20.3-9.2l-.1-10.3H55.6v-3c0-1.8 1.4-3.2 3.2-3.2h25.8c9 0 15.6-6.3 15.6-15.6V54.5c0-9.3-7.6-14.8-14.8-14.8h-8.8v12c0 5-4 9-9 9H66.6c-5 0-9 4-9 9v20.4c0 5 4 9 9 9h20.6c5 0 9-4.2 9-9.3l-.1-.5v.1z" fill="#FFE873"/><circle cx="43.5" cy="18.5" r="4.5" fill="#fff"/><circle cx="66.5" cy="91.5" r="4.5" fill="#111"/></svg>
                            Python Integration
                        </h2>
                        <p class="section-lead">Capture runtime exceptions, trace backend worker performance, and send custom analytics from Django, Flask, FastAPI, or any Python script.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (sentry-sdk)</strong>
                            Automatic integration with Django, Flask, FastAPI, Celery, SQLAlchemy, and more via integration plugins.
                        </div>

                        <h4>1. Install sentry-sdk</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">pip install --upgrade sentry-sdk

# With framework integrations:
pip install "sentry-sdk[django]"
pip install "sentry-sdk[flask]"
pip install "sentry-sdk[fastapi]"</pre>
                        </div>

                        <h4>2. Initialize Sentry</h4>
                        <div class="callout callout-yellow">
                            <strong>⚠️ Numeric project ID required</strong>
                            The Sentry Python SDK validates that the project segment of the DSN is numeric and has no <code>tunnel</code> option. Give the project a numeric ID (e.g. <code>1</code>) or reverse-proxy <code>/api/1/envelope/</code> to <code>/api/&lt;PROJECT_ID&gt;/envelope/</code>.
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>Python</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import sentry_sdk
from sentry_sdk.integrations.django import DjangoIntegration  # or FlaskIntegration, etc.

sentry_sdk.init(
    dsn="http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
    integrations=[
        DjangoIntegration(transaction_style="url"),
    ],
    traces_sample_rate=1.0,
    environment="production",
    release="my-app@1.0.0",
    send_default_pii=True,  # includes request data in error reports
)</pre>
                        </div>

                        <h4>3. Capture Exceptions with Context</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Python</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import sentry_sdk

try:
    result = risky_database_call()
except Exception as e:
    with sentry_sdk.push_scope() as scope:
        scope.set_tag("component", "database")
        scope.set_tag("operation", "read_user")
        scope.set_context("db_info", {
            "pool_size": 20,
            "active_connections": 19,
            "query": "SELECT * FROM users WHERE id = ?",
        })
        scope.set_user({"id": user_id, "email": user_email})
        sentry_sdk.capture_exception(e)

# Capture a manual message
sentry_sdk.capture_message("Scheduled job skipped due to lock timeout", level="warning")</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (posthog)</strong>
                            Track backend events, job completions, configuration changes, and user actions via the PostHog Python library.
                        </div>

                        <h4>1. Install PostHog Python library</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">pip install posthog</pre>
                        </div>

                        <h4>2. Track Events</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Python</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">from posthog import Posthog

posthog = Posthog(
    project_api_key='<span class="active-key">[API_KEY]</span>',
    host='http://localhost:3000'
)

# Track a user action
posthog.capture(
    distinct_id='user_77a',
    event='export_completed',
    properties={
        'format': 'csv',
        'row_count': 15420,
        'duration_ms': 840,
        '$release': '2.4.0',
        '$environment': 'production',
    }
)

# Or use raw HTTP (no extra dependency)
import urllib.request, json

payload = json.dumps({
    "api_key": "<span class="active-key">[API_KEY]</span>",
    "event": "script_finished",
    "properties": {
        "distinct_id": "cron_worker_01",
        "duration_sec": 14.2,
        "records_processed": 5000,
    }
}).encode()

urllib.request.urlopen(
    urllib.request.Request(
        "http://localhost:3000/capture/",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
)</pre>
                        </div>
                    </div>

                    <!-- JAVA -->
                    <div class="doc-section" id="doc-java">
                        <h2>
                            <svg width="22" height="22" viewBox="0 0 40 40" style="margin-right:8px;display:inline-block;vertical-align:middle;"><path d="M15.2 2.1c-.8.8-1 1.7-.8 2.6.2.9.8 1.6 1.4 2.2.8.8 1.7 1.4 2.6 2.1 1.2.9 2.5 1.9 3.1 3.4.6 1.4.3 3-.6 4.2-1.4 1.8-3.9 2.5-6.1 2.2.5-.2.9-.6 1.2-1 .5-.7.7-1.6.5-2.5-.2-.9-.7-1.7-1.4-2.3-.9-.9-1.9-1.6-2.9-2.4-1.2-.9-2.5-2-3-3.6-.5-1.5-.2-3.2.8-4.4C11 .8 13.3.1 15.2 2.1z" fill="#EA2D42"/><path d="M22.5 5.5c-.5.6-.7 1.3-.5 2 .2.7.6 1.2 1 1.7.6.6 1.3 1.1 2 1.6.9.7 1.9 1.4 2.4 2.6.5 1.1.2 2.3-.5 3.2-1.1 1.4-3 1.9-4.7 1.7.4-.2.7-.5.9-.8.4-.5.5-1.2.4-1.9-.1-.7-.5-1.3-1-1.7-.7-.7-1.5-1.2-2.2-1.8-.9-.7-1.9-1.5-2.3-2.7-.4-1.1-.2-2.4.6-3.3 1.1-1.4 3-1.9 4.7-1.7z" fill="#F0931B"/><path d="M4 23.5c0 1.5 1.2 2.7 2.7 2.7H25c1.5 0 2.7-1.2 2.7-2.7v-7.5H4v7.5zm25.5-5.5H27v4h2.5c.8 0 1.5-.7 1.5-1.5v-1c0-.8-.7-1.5-1.5-1.5z" fill="#5382A1"/><path d="M2 30c0 .6.4 1 1 1h26c.6 0 1-.4 1-1v-1H2v1z" fill="#5382A1"/></svg>
                            Java / Spring Integration
                        </h2>
                        <p class="section-lead">Track JVM exceptions, Spring Boot request failures, database timeouts, and thread deadlocks. Supports Maven and Gradle projects.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (Sentry Java SDK)</strong>
                            Automatic Spring Boot integration captures all unhandled controller exceptions, scheduled task failures, and async errors.
                        </div>

                        <h4>1. Maven — Add Dependency</h4>
                        <div class="code-box">
                            <div class="code-header"><span>pom.xml</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">&lt;dependency&gt;
    &lt;groupId&gt;io.sentry&lt;/groupId&gt;
    &lt;artifactId&gt;sentry-spring-boot-starter-jakarta&lt;/artifactId&gt;
    &lt;version&gt;7.5.0&lt;/version&gt;
&lt;/dependency&gt;

&lt;!-- Or for plain Java without Spring: --&gt;
&lt;dependency&gt;
    &lt;groupId&gt;io.sentry&lt;/groupId&gt;
    &lt;artifactId&gt;sentry&lt;/artifactId&gt;
    &lt;version&gt;7.5.0&lt;/version&gt;
&lt;/dependency&gt;</pre>
                        </div>

                        <h4>2. Initialize Sentry</h4>
                        <div class="callout callout-yellow">
                            <strong>⚠️ Numeric project ID required</strong>
                            The Sentry Java SDK validates that the project segment of the DSN is numeric and has no built-in tunnel option. Either give the project a numeric ID (e.g. <code>1</code>) or reverse-proxy <code>/api/1/envelope/</code> to <code>/api/&lt;PROJECT_ID&gt;/envelope/</code> in nginx. The example below assumes the project ID is <code>1</code>.
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>Java</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import io.sentry.Sentry;

public class Application {
    public static void main(String[] args) {
        Sentry.init(options -> {
            options.setDsn("http://<span class="active-key">[API_KEY]</span>@localhost:3000/1");
            options.setBeforeSend((event, hint) -> event); // optional event filter
            options.setTracesSampleRate(1.0);
            options.setEnvironment("production");
            options.setRelease("my-app@1.0.0");
            options.setEnableUncaughtExceptionHandler(true);
        });

        SpringApplication.run(Application.class, args);
    }
}</pre>
                        </div>

                        <h4>3. Capture Exceptions</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Java</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import io.sentry.Sentry;

try {
    paymentGateway.processTransaction(orderId, amount);
} catch (PaymentException e) {
    Sentry.withScope(scope -> {
        scope.setTag("module", "payments");
        scope.setTag("currency", "USD");
        scope.setExtra("orderId", orderId);
        scope.setExtra("amount", amount);
        scope.setUser(new io.sentry.protocol.User() {{ setId(userId); }});
        Sentry.captureException(e);
    });
}</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (HTTP Client)</strong>
                            No PostHog Java SDK needed — send events directly via the standard Java HTTP client.
                        </div>

                        <h4>Analytics Client</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Java (HTTP Client)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;

public class FortenAnalytics {
    private static final HttpClient client = HttpClient.newHttpClient();
    private static final String API_KEY = "<span class="active-key">[API_KEY]</span>";
    private static final String HOST    = "http://localhost:3000";

    public static void capture(String distinctId, String event, String propsJson) {
        String body = String.format(
            "{\"api_key\":\"%s\",\"event\":\"%s\",\"properties\":{\"distinct_id\":\"%s\",%s}}",
            API_KEY, event, distinctId, propsJson
        );
        HttpRequest req = HttpRequest.newBuilder()
            .uri(URI.create(HOST + "/capture/"))
            .header("Content-Type", "application/json")
            .POST(HttpRequest.BodyPublishers.ofString(body))
            .build();
        client.sendAsync(req, HttpResponse.BodyHandlers.ofString())
            .thenAccept(r -> System.out.println("Analytics sent: " + r.statusCode()));
    }
}

// Usage:
FortenAnalytics.capture("user_992", "feature_used",
    "\"feature\":\"dark_mode\",\"$release\":\"1.0.0\",\"$environment\":\"production\""
);</pre>
                        </div>
                    </div>

                    <!-- C# / UNITY -->
                    <div class="doc-section" id="doc-csharp">
                        <h2>C# / Unity Integration</h2>
                        <p class="section-lead">Capture exceptions in .NET applications, ASP.NET Core APIs, WPF/WinForms desktop apps, and Unity game builds. The Sentry .NET SDK supports all modern .NET targets.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (Sentry .NET SDK)</strong>
                            Automatically captures unhandled CLR exceptions, async task failures, and Windows application crashes.
                        </div>

                        <h4>1. Install via NuGet</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal / Package Manager Console</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre"># .NET CLI:
dotnet add package Sentry

# ASP.NET Core:
dotnet add package Sentry.AspNetCore

# Unity (via Unity Package Manager — add to manifest.json):
# "io.sentry.unity": "https://github.com/getsentry/sentry-unity.git#1.5.0"</pre>
                        </div>

                        <h4>2. Initialize in .NET / ASP.NET Core</h4>
                        <div class="callout callout-yellow">
                            <strong>⚠️ Numeric project ID required</strong>
                            The Sentry .NET SDK requires a numeric project segment in the DSN. Give the project a numeric ID (e.g. <code>1</code>) or reverse-proxy <code>/api/1/envelope/</code> to <code>/api/&lt;PROJECT_ID&gt;/envelope/</code>. The examples use project ID <code>1</code>.
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>Program.cs</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">using Sentry;

// Console / Worker Service:
SentrySdk.Init(o =>
{
    o.Dsn = "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1";
    o.TracesSampleRate = 1.0;
    o.Environment = "production";
    o.Release = "my-app@1.0.0";
});

// ASP.NET Core (in WebApplication.CreateBuilder):
builder.WebHost.UseSentry(o =>
{
    o.Dsn = "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1";
    o.TracesSampleRate = 1.0;
    o.Environment = "production";
});</pre>
                        </div>

                        <h4>3. Capture Exceptions</h4>
                        <div class="code-box">
                            <div class="code-header"><span>C#</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">using Sentry;

try
{
    await _dbContext.SaveChangesAsync();
}
catch (Exception ex)
{
    SentrySdk.ConfigureScope(scope =>
    {
        scope.SetTag("layer", "database");
        scope.SetTag("operation", "SaveChangesAsync");
        scope.SetExtra("entity_count", _dbContext.ChangeTracker.Entries().Count());
    });
    SentrySdk.CaptureException(ex);
    throw; // re-throw after reporting
}

// Capture a non-exception event
SentrySdk.CaptureMessage("Memory usage exceeded 80% threshold", SentryLevel.Warning);</pre>
                        </div>

                        <h4>4. Unity — Initialize in a MonoBehaviour</h4>
                        <div class="code-box">
                            <div class="code-header"><span>SentryInit.cs (Unity)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">// Sentry Unity SDK is configured through the Sentry wizard / config asset.
// Use a numeric project ID in the DSN (e.g. /1) or proxy /api/1/envelope/.
// All unhandled C# exceptions are captured automatically.
// For manual capture:
using Sentry;

public class GameManager : MonoBehaviour
{
    void OnLevelLoad(int level)
    {
        SentrySdk.AddBreadcrumb(
            message: $"Level {level} loaded",
            category: "game",
            level: BreadcrumbLevel.Info
        );
    }

    void SaveGameFailed(Exception e)
    {
        SentrySdk.ConfigureScope(scope => scope.SetTag("scene", UnityEngine.SceneManagement.SceneManager.GetActiveScene().name));
        SentrySdk.CaptureException(e);
    }
}</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (HttpClient)</strong>
                            Send events via .NET's built-in <code>HttpClient</code>. No extra package required.
                        </div>

                        <div class="code-box">
                            <div class="code-header"><span>C# (HttpClient)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">using System.Net.Http;
using System.Text;
using System.Text.Json;

public static class Analytics
{
    private static readonly HttpClient _http = new();
    private const string ApiKey = "<span class="active-key">[API_KEY]</span>";
    private const string Host   = "http://localhost:3000";

    public static async Task CaptureAsync(string distinctId, string eventName,
        object? properties = null)
    {
        var payload = JsonSerializer.Serialize(new
        {
            api_key    = ApiKey,
            @event     = eventName,
            properties = new
            {
                distinct_id  = distinctId,
                release      = "1.0.0",
                environment  = "production",
                extra        = properties,
            }
        });

        await _http.PostAsync(
            Host + "/capture/",
            new StringContent(payload, Encoding.UTF8, "application/json")
        );
    }
}

// Usage:
await Analytics.CaptureAsync("user_abc", "settings_saved", new {
    theme = "dark",
    language = "en",
    window_mode = "fullscreen",
});</pre>
                        </div>
                    </div>

                    <!-- GO -->
                    <div class="doc-section" id="doc-go">
                        <h2>Go Integration</h2>
                        <p class="section-lead">Error tracking and custom analytics for Go microservices, CLI tools, and HTTP servers. The Sentry Go SDK integrates with net/http, Gin, Echo, and Fiber.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (Sentry Go SDK)</strong>
                            Captures panics, goroutine crashes, and manually reported errors with stack traces resolved from debug symbols.
                        </div>

                        <h4>1. Install Sentry Go SDK</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">go get github.com/getsentry/sentry-go</pre>
                        </div>

                        <h4>2. Initialize and Capture Errors</h4>
                        <div class="callout callout-red">
                            <strong>DSN Routing in Go</strong>
                            The Go SDK does not have a built-in <code>tunnel</code> option and validates the numeric project ID in the DSN. Either create the project with a numeric ID (e.g. <code>1</code>) or supply a custom <code>HTTPTransport</code> that rewrites requests to the real FortenLog envelope endpoint (shown below). An nginx rewrite of <code>/api/1/envelope/</code> to <code>/api/&lt;PROJECT_ID&gt;/envelope/</code> works too.
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>main.go</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">package main

import (
    "log"
    "net/http"
    "net/url"
    "time"

    sentry "github.com/getsentry/sentry-go"
)

// rewriteTransport sends every Sentry request to the FortenLog envelope URL.
type rewriteTransport struct {
    target string
}

func (t *rewriteTransport) RoundTrip(req *http.Request) (*http.Response, error) {
    u, err := url.Parse(t.target)
    if err != nil {
        return nil, err
    }
    clone := req.Clone(req.Context())
    clone.URL = u
    clone.Host = u.Host
    return http.DefaultTransport.RoundTrip(clone)
}

func main() {
    err := sentry.Init(sentry.ClientOptions{
        Dsn: "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
        HTTPTransport: &amp;rewriteTransport{
            target: "http://localhost:3000/api/<span class="active-project">[PROJECT_ID]</span>/envelope/?sentry_key=<span class="active-key">[API_KEY]</span>",
        },
        TracesSampleRate: 1.0,
        Environment:      "production",
        Release:          "my-service@1.0.0",
    })
    if err != nil {
        log.Fatalf("sentry.Init: %v", err)
    }
    defer sentry.Flush(2 * time.Second)

    // Recover from panics and send to FortenLog
    defer func() {
        if r := recover(); r != nil {
            sentry.CurrentHub().Recover(r)
            sentry.Flush(2 * time.Second)
        }
    }()

    runApp()
}

func runApp() {
    // Manual error capture
    if err := riskyOperation(); err != nil {
        sentry.WithScope(func(scope *sentry.Scope) {
            scope.SetTag("component", "worker")
            scope.SetExtra("retryCount", 3)
            sentry.CaptureException(err)
        })
    }
}
</pre>
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (net/http)</strong>
                            Use Go's standard library — no external dependency needed.
                        </div>

                        <div class="code-box">
                            <div class="code-header"><span>Go</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">package analytics

import (
    "bytes"
    "encoding/json"
    "net/http"
)

const (
    apiKey = "<span class="active-key">[API_KEY]</span>"
    host   = "http://localhost:3000"
)

type Event struct {
    APIKey     string         \`json:"api_key"\`
    Event      string         \`json:"event"\`
    Properties map[string]any \`json:"properties"\`
}

func Capture(distinctID, eventName string, props map[string]any) error {
    if props == nil {
        props = make(map[string]any)
    }
    props["distinct_id"] = distinctID

    body, err := json.Marshal(Event{
        APIKey:     apiKey,
        Event:      eventName,
        Properties: props,
    })
    if err != nil {
        return err
    }

    resp, err := http.Post(host+"/capture/", "application/json", bytes.NewReader(body))
    if err != nil {
        return err
    }
    defer resp.Body.Close()
    return nil
}

// Usage:
// analytics.Capture("worker_01", "job_completed", map[string]any{
//     "$release":     "2.1.0",
//     "$environment": "production",
//     "duration_ms":  142,
//     "records":      5000,
// })</pre>
                        </div>
                    </div>

                    <!-- RUST -->
                    <div class="doc-section" id="doc-rust">
                        <h2>Rust Integration</h2>
                        <p class="section-lead">Native error tracking for Rust applications. The Sentry Rust SDK captures panics, backtraces, and manually reported errors with zero overhead in release builds.</p>

                        <div class="callout callout-purple">
                            <strong>🛡️ PART A: Error Tracking (sentry-rust)</strong>
                            Captures panics via the panic hook integration. Works with async Tokio applications, Axum/Actix-Web servers, and CLI tools.
                        </div>

                        <h4>1. Add to Cargo.toml</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Cargo.toml</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">[dependencies]
sentry = { version = "0.34", features = ["reqwest", "rustls", "backtrace", "anyhow"] }

# For async applications:
sentry-tokio = "0.34"</pre>
                        </div>

                        <h4>2. Initialize the Sentry Guard</h4>
                        <div class="code-box">
                            <div class="code-header"><span>main.rs</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">use std::sync::Arc;

fn main() {
    // The guard must be kept alive for the duration of the program.
    // Dropping it flushes remaining events.
    let _sentry = sentry::init((
        "http://<span class="active-key">[API_KEY]</span>@localhost:3000/1",
        sentry::ClientOptions {
            server_name: Some(Arc::from("localhost")),
            release: sentry::release_name!(),
            environment: Some("production".into()),
            traces_sample_rate: 1.0,
            ..Default::default()
        },
    ));

    // Panic hook is registered automatically.
    // Any panic will be captured and sent before the process exits.

    run_application();
}

fn risky_operation() -> Result&lt;(), anyhow::Error&gt; {
    // anyhow errors are captured with full backtrace
    Err(anyhow::anyhow!("Database connection pool exhausted"))
}

fn run_application() {
    if let Err(e) = risky_operation() {
        sentry::capture_anyhow(&amp;e);
        eprintln!("Error: {e:#}");
    }
}</pre>
                        </div>

                        <h4>3. Manual Capture with Scope</h4>
                        <div class="code-box">
                            <div class="code-header"><span>Rust</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">use sentry::{configure_scope, capture_message, Level};

// Add context to a scope before capturing
configure_scope(|scope| {
    scope.set_tag("component", "ingest_worker");
    scope.set_extra("queue_depth", 1024.into());
    scope.set_user(Some(sentry::User {
        id: Some("worker_01".into()),
        ..Default::default()
    }));
});

// Capture a plain message
capture_message("Rate limit threshold reached", Level::Warning);

// Capture any std::error::Error
let err: Box&lt;dyn std::error::Error&gt; = "connection timeout".into();
sentry::capture_error(err.as_ref());</pre>
                        </div>

                        <div class="callout callout-red">
                            <strong>DSN Project ID Routing in Rust</strong>
                            The <code>sentry-rust</code> crate constructs the envelope URL directly from the DSN. If your Project ID is a text slug, the SDK will send to <code>/api/1/envelope/</code> (from the fake <code>/1</code> in the DSN). You must set up a reverse proxy rule to rewrite <code>/api/1/envelope/</code> → <code>/api/[PROJECT_ID]/envelope/</code>. Alternatively, use a numeric project ID when creating the project if your routing supports it.
                        </div>

                        <div class="doc-divider"></div>
                        <div class="callout callout-yellow">
                            <strong>📊 PART B: Custom Analytics (reqwest)</strong>
                            Send PostHog-compatible analytics events using reqwest. No extra SDK needed.
                        </div>

                        <div class="code-box">
                            <div class="code-header"><span>Rust (reqwest + tokio)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">[dependencies]
reqwest = { version = "0.12", features = ["json"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }</pre>
                        </div>
                        <div class="code-box">
                            <div class="code-header"><span>analytics.rs</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">use serde_json::{json, Value};

const API_KEY: &amp;str = "<span class="active-key">[API_KEY]</span>";
const HOST:    &amp;str = "http://localhost:3000";

pub async fn capture(
    client: &amp;reqwest::Client,
    distinct_id: &amp;str,
    event: &amp;str,
    props: Value,
) -> anyhow::Result&lt;()&gt; {
    let mut properties = props;
    properties["distinct_id"] = distinct_id.into();

    let body = json!({
        "api_key":    API_KEY,
        "event":      event,
        "properties": properties,
    });

    client
        .post(format!("{HOST}/capture/"))
        .json(&amp;body)
        .send()
        .await?
        .error_for_status()?;

    Ok(())
}

// Usage:
// let client = reqwest::Client::new();
// capture(&amp;client, "worker_01", "job_finished", json!({
//     "$release":     "1.0.0",
//     "$environment": "production",
//     "duration_ms":  84,
//     "items_processed": 2000,
// })).await?;</pre>
                        </div>
                    </div>
                    <!-- SECURITY -->
                    <div class="doc-section" id="doc-security">
                        <h2><span>🛡️</span> Security, Privacy &amp; Hardening</h2>
                        <p class="section-lead">FortenLog is a self-hosted service: all telemetry, accounts and AI secrets stay on your infrastructure. This page describes the controls that exist in the current code, and the ones that do not exist yet.</p>

                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>Password &amp; Session Security</h4>
                                <p>Passwords are hashed with <strong>Argon2id</strong> (m=19456, t=2, p=1) and rehashed on login when parameters change. Sessions use 256-bit secrets stored as SHA-256 hashes, with a 24-hour absolute lifetime and a configurable idle timeout. Logout, password changes and role/account changes revoke sessions.</p>
                            </div>
                            <div class="info-panel">
                                <h4>CSRF &amp; Cookies</h4>
                                <p>State-changing admin/API requests require the <code>X-FortenLog-Request</code> header plus an <code>Origin</code> check. Cookies are <code>HttpOnly</code> and <code>SameSite=Strict</code>; on HTTPS the session cookie uses the <code>__Host-</code> prefix. Login throttling is applied per IP and per account with progressive delays and uniform error messages.</p>
                            </div>
                        </div>

                        <div class="info-grid" style="margin-top:16px;">
                            <div class="info-panel">
                                <h4>RBAC &amp; Project Isolation</h4>
                                <p>Admin accounts see every project. Non-admin users are restricted to an explicit list of project IDs (<code>allowed_projects</code>); the special value <code>all</code> does not grant access to non-admins for dashboards/analytics. Each project has its own SQLite database file, so project data is physically separated.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Scoped REST API Tokens</h4>
                                <p>Tokens in the <code>/v1</code> API are prefixed <code>flpat_</code>, shown once, stored as SHA-256 hashes, bound to project IDs and scopes, and support optional expiry and IP CIDR allowlists. Manage and rotate them under <strong>Settings → API Keys</strong> (admin only).</p>
                            </div>
                            <div class="info-panel">
                                <h4>PII Handling</h4>
                                <p>Every ingested payload (Sentry envelope and PostHog capture) is recursively stripped of keys <code>password</code>, <code>token</code>, <code>secret</code>, <code>email</code>, <code>user_name</code>, <code>full_name</code> and <code>api_key</code>. Strings containing <code>/Users/</code> or <code>\Users\</code> paths are masked. Client IPs are stored masked, and HWIDs/IPs older than <code>compression_age_days</code> are redacted in bulk.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Rate Limits &amp; Body Limits</h4>
                                <p>Public ingestion is limited per IP (100 requests / 60 s for capture; 100 / 60 s for envelopes, skipping loopback) and per project+IP (5 events / 200 KB per 10 min; 10 events per 24 h). Request bodies are capped at 512 KB for public ingestion, 4 MB for the AI router, 8 KB for login endpoints. Duplicate events above 50 per cache window are dropped with <code>200</code>.</p>
                            </div>
                        </div>

                        <h3>Transport, Headers &amp; Proxy Awareness</h3>
                        <ul>
                            <li>Strict Content-Security-Policy and security headers (<code>X-Content-Type-Options</code>, <code>X-Frame-Options</code>, <code>Referrer-Policy</code>, <code>Permissions-Policy</code>); HSTS is only emitted on HTTPS requests (based on <code>X-Forwarded-Proto</code>).</li>
                            <li>Admin and API JSON responses use <code>Cache-Control: no-store</code>.</li>
                            <li>Unknown <code>/api/...</code> paths return <code>404</code>; the auth middleware is deny-by-default.</li>
                            <li>Optional stealth mode (<code>FORTENLOG_STEALTH_MODE=true</code>) makes unauthenticated admin-API failures return <code>404</code> instead of <code>401</code>. It does not hide the static UI, public ingestion routes or the API-key-authenticated <code>/v1</code> API.</li>
                            <li>Forwarded IP headers are trusted only from peers listed in <code>FORTENLOG_TRUSTED_PROXIES</code>; otherwise the direct socket address is used.</li>
                            <li>Optional admin-panel IP/CIDR allowlist via <code>FORTENLOG_ADMIN_ALLOWED_IPS</code> (independent from public ingestion endpoints).</li>
                            <li>Outbound HTTP (uptime probes) uses SSRF protection: private, loopback, link-local and metadata ranges are blocked by default and redirects are re-validated (max 3). Allow internal targets explicitly with <code>FORTENLOG_OUTBOUND_ALLOWED_CIDRS</code>.</li>
                        </ul>

                        <h3>AI Secrets at Rest</h3>
                        <p>The AI provider API key and optional GitHub token are encrypted with <strong>AES-256-GCM</strong> (random 96-bit nonce per value). The master key comes from <code>FORTENLOG_AI_MASTER_KEY</code> or is generated once into <code>data/ai_master.key</code> with mode <code>0600</code>. Secrets are never returned by the API (only <code>has_api_key</code>/<code>has_github_token</code> booleans), never written to audit entries, and provider/network error messages are sanitized (<code>***</code>) before being surfaced.</p>

                        <h3>Audit Log</h3>
                        <p>Administrative actions (logins, project changes, backups/restores, API key operations, AI configuration, purges) are appended to the audit log in <code>system.db</code>. Entries contain action, user, timestamp, masked IP and details — never passwords, cookies, session secrets, full tokens or Authorization headers. Old entries are pruned according to <code>FORTENLOG_AUDIT_RETENTION_DAYS</code> (default 90). Administrators can also purge entries older than 14, 30, 90, 180 or 365 days from <strong>Settings → Audit</strong> after re-entering their password; the purge itself is recorded as <code>PURGE_AUDIT_LOG</code>.</p>

                        <h3>What is NOT implemented yet</h3>
                        <div class="callout callout-red">
                            <strong>Be aware of these limitations</strong>
                            <ul>

                                <li><strong>No enforced 2FA.</strong> TOTP setup/verify endpoints exist but login does not require a second factor. WebAuthn endpoints are mock implementations and are disabled unless <code>FORTENLOG_ALLOW_MOCK_WEBAUTHN=true</code>.</li>
                                <li><strong>No alerting engine.</strong> Settings contains Email (SMTP) and Webhook channel forms, and their values can be stored in system settings, but there is no background delivery engine sending alerts. Uptime state changes are only written to the server log.</li>
                                <li><strong>No database encryption at rest.</strong> SQLite files in the data directory are plain files protected by filesystem permissions (backups are created with 0700 dirs / 0600 files). Use disk encryption if required.</li>
                            </ul>
                        </div>
                    </div>

                    <!-- DATABASES -->
                    <div class="doc-section" id="doc-databases">
                        <h2><span>💿</span> Databases &amp; Storage Architecture</h2>
                        <p class="section-lead">FortenLog uses a multi-tenant SQLite layout: one system database plus one database file per project. Everything lives in a single data directory that can be backed up, moved or mounted on a volume.</p>

                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>Isolated Per-Project Databases</h4>
                                <p><code>system.db</code> stores admin accounts, projects registry, system settings, AI chats/config/usage, API key records and the audit log. Each project has its own <code>projects/&lt;id&gt;.db</code> with its events, payloads, stack traces, sessions, analytics rollups and dashboards.</p>
                            </div>
                            <div class="info-panel">
                                <h4>SQLite Tuning</h4>
                                <p>All connections use <code>journal_mode=WAL</code>, <code>synchronous=NORMAL</code>, 8 MB page cache, 32 MB mmap, <code>temp_store=MEMORY</code>, 2 worker threads and a 5-second busy timeout. Each project also has a bounded in-process Moka query cache (default 256 MB weight limit, configurable per project as <code>cache_size_mb</code>).</p>
                            </div>
                        </div>

                        <div class="info-grid" style="margin-top:16px;">
                            <div class="info-panel">
                                <h4>Payload Compression &amp; Truncation</h4>
                                <p>Raw event payloads are compressed with <strong>Zstandard level 3</strong> before storage. PostHog event JSON larger than 512 KB is truncated and marked <code>...[TRUNCATED]</code>; requests above 512 KB are rejected by the body limit. There is no multi-megabyte payload allowance.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Retention &amp; PII Aging</h4>
                                <p>Global retention defaults to 14 days (configurable 1–3650, overridable per project). PostHog analytics rows are kept for at least 420 days. After <code>compression_age_days</code> (default 30) old PostHog payloads are dropped and old IP/HWID values are masked, while event rows stay so charts remain intact. Sessions and analytics rollups older than retention are deleted.</p>
                            </div>
                        </div>

                        <h3>Disk Layout</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Data Directory</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">data/                      # FORTENLOG_DATA_DIR (default ./data; /app/data in Docker)
├── system.db              # Accounts, projects, settings, AI config/usage, audit log
├── system.db-wal / -shm   # SQLite WAL sidecars
├── ai_master.key          # AI secret encryption key (mode 0600)
├── .initial_admin_password # Written only if the admin password was generated
├── projects/
│   ├── my-app.db          # Events, payloads, sessions, dashboards for "my-app"
│   └── staging.db
└── backups/
    ├── system_1767225600.db       # Manual/system backup (unix timestamp)
    └── my-app_1767225600.db       # Project backup (VACUUM INTO)</pre>
                        </div>

                        <h3>Storage &amp; Backup Operations</h3>
                        <p>All of these require an administrator session; state-changing calls are sent from the UI with the <code>X-FortenLog-Request</code> header. They are not available with Bearer API tokens.</p>
                        <table class="param-table">
                            <thead><tr><th>UI action</th><th>Endpoint</th><th>Effect</th></tr></thead>
                            <tbody>
                                <tr><td>Storage stats</td><td><code>GET /api/settings/storage</code> (also <code>/api/system/storage</code>)</td><td>Total footprint including WAL/SHM, per-project size and event count, free disk space, last vacuum time.</td></tr>
                                <tr><td>Backup project</td><td><code>POST /api/settings/storage/:id/backup</code></td><td>Creates <code>backups/:id_&lt;timestamp&gt;.db</code> via <code>VACUUM INTO</code> with private permissions.</td></tr>
                                <tr><td>Create full system backup</td><td><code>POST /api/system/backup</code></td><td>Hot backup of <code>system.db</code> into <code>backups/system_&lt;timestamp&gt;.db</code>.</td></tr>
                                <tr><td>List backups</td><td><code>GET /api/system/backups</code></td><td>Lists <code>*.db</code> files with size, type, project id and timestamp.</td></tr>
                                <tr><td>Restore backup</td><td><code>POST /api/system/backups/:filename/restore</code></td><td>Restores system or project DB. Project snapshots are integrity-checked, sidecars dropped and the file swapped atomically; system restore uses SQLite backup API.</td></tr>
                                <tr><td>Delete backup</td><td><code>DELETE /api/system/backups/:filename</code></td><td>Removes the snapshot file (validated filename characters, <code>.db</code> only).</td></tr>
                                <tr><td>Optimize project / all</td><td><code>POST /api/settings/storage/:id/vacuum</code>, <code>POST /api/system/vacuum</code></td><td>Runs SQLite <code>VACUUM</code> to reclaim free pages.</td></tr>
                                <tr><td>Purge project data</td><td><code>POST /api/issues/clear/:id</code></td><td>Clears events/issues/telemetry for that project while keeping the project ID and API key.</td></tr>
                                <tr><td>Run compression now</td><td><code>POST /api/system/maintenance/compress</code></td><td>Runs the retention/PII-aging pass immediately instead of waiting for the background worker.</td></tr>
                            </tbody>
                        </table>

                        <h3>Automatic Maintenance</h3>
                        <ul>
                            <li>The background worker runs retention/PII pruning and <code>PRAGMA optimize</code>; it does not run full <code>VACUUM</code> automatically (that stays an explicit action).</li>
                            <li><strong>Automated backups</strong> can be enabled in <strong>Settings → Storage</strong>: <code>auto_backup_enabled=true</code>, schedule (<code>hourly</code>, <code>twice_daily</code>, <code>daily</code>, <code>three_times_weekly</code>, <code>weekly</code>) and <code>backup_retention_limit</code> (number of snapshots kept per database, default 2). The worker creates snapshots of <code>system.db</code> and every project database into <code>data/backups/</code> and prunes older ones.</li>
                            <li>Storage policy settings (<code>max_storage_mb</code>, <code>auto_purge_enabled</code>, <code>compression_age_days</code>, <code>retention_days</code>) are stored in <code>system_settings</code>; when the total footprint exceeds the configured cap and auto-purge is on, old data is pruned.</li>
                        </ul>

                        <div class="callout callout-yellow">
                            <strong>Backups live on the same disk by default.</strong>
                            Snapshots in <code>data/backups/</code> protect against bad changes, not disk loss. Copy them off-host (for example with <code>deployment/backup.sh</code>, which snapshots the Docker data directory into a timestamped tar.gz) and keep the data directory on a backed-up volume.
                        </div>
                    </div>

                    <!-- MONITORING -->
                    <div class="doc-section" id="doc-monitoring">
                        <h2><span>⚙️</span> Uptime Monitors</h2>
                        <p class="section-lead">FortenLog can probe HTTP/HTTPS endpoints on a schedule, record latency and status codes, and show a 24-hour uptime percentage. Alerts are not delivered yet; state changes are recorded in the system log.</p>

                        <div class="info-grid">
                            <div class="info-panel">
                                <h4>HTTP(S) Probes</h4>
                                <p>Each monitor stores a name (up to 128 characters), URL, interval (default 60 s, clamped to 10–86400 s) and a status (<code>up</code>, <code>down</code> or <code>unknown</code> initially). Probes measure latency in milliseconds and whether the endpoint responded successfully.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Logs &amp; Uptime</h4>
                                <p>Probe results are stored as logs with timestamp, latency, HTTP status code and an up/down flag. The API returns recent logs, average latency and <code>uptime_percent_24h</code>. Logs older than 30 days are removed by the background worker.</p>
                            </div>
                            <div class="info-panel">
                                <h4>Failure verification &amp; backoff</h4>
                                <p>Each monitor runs on its own configured interval. If a probe fails, the first failure is unconfirmed and retried after 3 seconds; a transient blip is not recorded as downtime. Confirmed failures are retried after 1 minute, then 5 minutes, then every 10 minutes until the endpoint recovers, at which point the normal interval resumes.</p>
                            </div>
                        </div>

                        <h3>Managing Monitors</h3>
                        <ol class="step-list">
                            <li>Open <strong>Uptime</strong> in the sidebar (admin only for create/delete).</li>
                            <li>Click <strong>Add Monitor</strong> and enter the full URL including scheme (for example <code>https://api.example.com/health</code>).</li>
                            <li>Set the check interval in seconds. The server clamps values to the 10–86400 second range.</li>
                            <li>Save. The monitor is persisted per project and checked by the background worker.</li>
                        </ol>

                        <h3>API</h3>
                        <table class="param-table">
                            <thead><tr><th>Endpoint</th><th>Purpose</th></tr></thead>
                            <tbody>
                                <tr><td><code>GET /api/uptime</code></td><td>List monitors visible to the current user (filterable by project access).</td></tr>
                                <tr><td><code>POST /api/uptime</code></td><td>Create a monitor (admin only; validates URL, name and project access).</td></tr>
                                <tr><td><code>GET /api/uptime/:id/logs</code></td><td>Recent probe logs, average latency and 24-hour uptime percentage.</td></tr>
                                <tr><td><code>DELETE /api/uptime/:id</code></td><td>Delete a monitor (admin only).</td></tr>
                                <tr><td><code>GET /v1/projects/:id/uptime</code>, <code>GET /v1/projects/:id/uptime/:monitor_id/logs</code></td><td>Read-only API-token endpoints (scope <code>uptime:read</code>).</td></tr>
                            </tbody>
                        </table>

                        <h3>SSRF Protection &amp; Limitations</h3>
                        <ul>
                            <li>Outbound URLs are validated before every request: only HTTP/HTTPS are allowed, and private, loopback, link-local and cloud-metadata ranges are blocked unless listed in <code>FORTENLOG_OUTBOUND_ALLOWED_CIDRS</code>. Redirects are re-validated and limited to 3 hops.</li>
                            <li>There is <strong>no TCP, ICMP or TLS-certificate expiry monitoring</strong> and no expected-status-code configuration; probes are HTTP GET checks.</li>
                            <li>There is <strong>no SMTP or webhook alert delivery</strong>. When a monitor changes state the server logs a <code>[SYSTEM_ALERT]</code> / <code>[SYSTEM_INFO]</code> line; the Email/Webhook forms in Settings store configuration values only.</li>
                            <li>Monitor creation and deletion require an administrator; non-admin users get <code>403</code>.</li>
                        </ul>
                    </div>

                    <!-- DEPLOYMENT -->
                    <div class="doc-section" id="doc-deployment">
                        <h2><span>🚀</span> Deployment &amp; Configuration</h2>
                        <p class="section-lead">FortenLog ships as a single Rust binary with the UI embedded, or as a hardened Docker image with a Compose deployment stack. Both use the same data directory layout and environment variables.</p>

                        <h3>Option 1 — Setup script (Docker Compose)</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">git clone https://github.com/Envel-Nikita-Gutsenkov/FortenLog.git
cd FortenLog
chmod +x setup.sh
./setup.sh          # Windows PowerShell: .\setup.ps1</pre>
                        </div>
                        <p>The script asks for port, domain and admin user, writes <code>.env</code> with mode <code>600</code> and never overwrites credentials on an existing installation. If no password is supplied, a random admin password is generated and shown once (or written to <code>data/.initial_admin_password</code> when the binary starts without <code>FORTENLOG_ADMIN_PASS</code>). Compose binds the app to <code>127.0.0.1:\${PORT}</code> by default; put a reverse proxy in front for public traffic.</p>

                        <h3>Option 2 — Guided production deployment</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Terminal</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">cd deployment
chmod +x prod_deploy.sh prod_update.sh backup.sh
./prod_deploy.sh</pre>
                        </div>
                        <p><code>prod_deploy.sh</code> supports host Nginx integration or a standalone containerized Nginx proxy (plus Certbot), generates hardened Nginx rules (<code>deployment/nginx.conf.template</code>), configures TLS certificate paths and can add an admin IP/CIDR allowlist. The Compose stack runs:</p>
                        <ul>
                            <li><code>fortenlog</code> — runtime user <code>65534:65534</code>, read-only root filesystem, all capabilities dropped, <code>no-new-privileges</code>, pids/memory/CPU limits, only <code>/app/data</code> (named volume) plus a 64 MB <code>/tmp</code> tmpfs writable; healthcheck on <code>/api/system/health</code>.</li>
                            <li><code>nginx</code> — immutable rootfs, minimal capabilities, separate rate-limit zones for ingestion, API v1 and admin; does not log query strings (Sentry keys stay out of access logs).</li>
                            <li><code>certbot</code> — webroot renewals into shared volumes.</li>
                        </ul>

                        <h3>Reverse proxy and correct client IPs</h3>
                        <div class="code-box">
                            <div class="code-header"><span>Minimal Nginx (host proxy)</span><button class="copy-btn" data-copy-docs="true">Copy</button></div>
                            <pre class="code-content-pre">server {
    listen 80;
    server_name telemetry.example.com;

    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}</pre>
                        </div>
                        <p>Set <code>FORTENLOG_TRUSTED_PROXIES</code> to the proxy's IP/CIDR ranges so <code>X-Forwarded-*</code> headers are honoured only from that proxy, and set <code>FORTENLOG_PUBLIC_ORIGIN=https://telemetry.example.com</code> for Origin validation and Secure cookies.</p>
                        <p>AI assistant requests can run for several minutes: up to <code>timeout_sec</code> per provider round (default 300s) across up to <code>max_tool_rounds</code> rounds (default 12). The bundled Nginx configurations set <code>proxy_read_timeout 600s;</code> and <code>proxy_send_timeout 600s;</code> in a dedicated <code>location ^~ /api/ai/</code> block. If you maintain your own reverse proxy, add the same block; otherwise long AI answers fail with a 504 Gateway Time-out page. You can also lower <code>timeout_sec</code> or <code>max_tool_rounds</code> in AI Settings.</p>

                        <h3>Environment variables</h3>
                        <table class="param-table">
                            <thead><tr><th>Variable</th><th>Default / meaning</th></tr></thead>
                            <tbody>
                                <tr><td><code>PORT</code> / <code>FORTENLOG_PORT</code></td><td>HTTP listen port (default <code>3000</code>).</td></tr>
                                <tr><td><code>FORTENLOG_BIND_ADDR</code></td><td>Bind address for the binary (default <code>0.0.0.0</code>; containers bind internally and Compose publishes <code>127.0.0.1:3000</code>).</td></tr>
                                <tr><td><code>FORTENLOG_DATA_DIR</code></td><td>Directory for <code>system.db</code>, <code>projects/</code>, <code>backups/</code>. Default derives from <code>FORTENLOG_DATABASE_URL</code> parent (or the bare path), else <code>./data</code>.</td></tr>
                                <tr><td><code>FORTENLOG_DATABASE_URL</code></td><td>Legacy path/URL hint (<code>/app/data/fortenlog.db</code> or <code>sqlite:///app/data/fortenlog.db</code>) used only to derive the data directory when <code>FORTENLOG_DATA_DIR</code> is unset.</td></tr>
                                <tr><td><code>FORTENLOG_ADMIN_USER</code></td><td>Initial admin username used on first start (default <code>admin</code>).</td></tr>
                                <tr><td><code>FORTENLOG_ADMIN_PASS</code></td><td>Initial admin password. If empty/unset, a random password is generated and written to <code>data/.initial_admin_password</code>; it is never printed to logs.</td></tr>
                                <tr><td><code>FORTENLOG_ADMIN_ALLOWED_IPS</code></td><td>Comma-separated IP/CIDR allowlist for admin routes; <code>*</code> disables (default).</td></tr>
                                <tr><td><code>FORTENLOG_TRUSTED_PROXIES</code></td><td>Comma-separated IP/CIDR ranges whose forwarded client IP headers are trusted.</td></tr>
                                <tr><td><code>FORTENLOG_PUBLIC_ORIGIN</code></td><td>Public HTTPS origin used for Origin validation and Secure cookie recommendations.</td></tr>
                                <tr><td><code>FORTENLOG_COOKIE_SECURE</code></td><td>Force <code>true</code> or disable <code>false</code> Secure cookies (local development over HTTP).</td></tr>
                                <tr><td><code>FORTENLOG_OUTBOUND_ALLOWED_CIDRS</code></td><td>Explicitly allow uptime probes to internal/private ranges blocked by SSRF protection.</td></tr>
                                <tr><td><code>FORTENLOG_AUDIT_RETENTION_DAYS</code></td><td>Audit pruning window (default <code>90</code>).</td></tr>
                                <tr><td><code>FORTENLOG_SESSION_IDLE_TIMEOUT_SECS</code></td><td>Session idle timeout override.</td></tr>
                                <tr><td><code>FORTENLOG_LOGIN_HISTORY_RETENTION_DAYS</code></td><td>Login history pruning window.</td></tr>
                                <tr><td><code>FORTENLOG_ALLOW_MOCK_WEBAUTHN</code></td><td>Enables mock WebAuthn endpoints (<code>true</code>); disabled by default.</td></tr>
                                <tr><td><code>FORTENLOG_AI_MASTER_KEY</code></td><td>32-byte hex key for AI secret encryption; if unset, generated into <code>data/ai_master.key</code>.</td></tr>
                                <tr><td><code>INGEST_CHANNEL_SIZE</code></td><td>Ingestion channel capacity (default <code>50000</code>).</td></tr>
                                <tr><td><code>INGEST_BATCH_SIZE</code> / <code>INGEST_BATCH_INTERVAL_SECS</code></td><td>Writer batching (defaults <code>500</code> events / <code>1</code> second).</td></tr>
                                <tr><td><code>RUST_LOG</code></td><td>Log filter, e.g. <code>info</code> (default <code>info</code>).</td></tr>
                            </tbody>
                        </table>

                        <h3>Health, upgrades and backups</h3>
                        <ul>
                            <li>Health check: <code>GET /api/system/health</code> returns <code>{"status":"ok"}</code> without authentication.</li>
                            <li>Upgrade with Compose: <code>git pull &amp;&amp; docker compose down &amp;&amp; docker compose up -d --build</code> (never pass <code>-v</code> to <code>down</code>). For the production stack use <code>deployment/prod_update.sh</code>, which preserves <code>.env</code>, credentials and the data volume and fixes volume ownership if migrating from older root-owned images.</li>
                            <li>Schema migrations are gated by <code>PRAGMA user_version</code> and run at startup; back up before major upgrades.</li>
                            <li>Snapshot backup: <code>deployment/backup.sh</code> uses <code>sqlite3 .backup</code> + integrity check inside the container, archives <code>system.db</code> and <code>projects/*.db</code> into <code>FORTENLOG_BACKUP_DIR</code> (default <code>/var/backups/fortenlog</code>), mode 600 temp file, retention via <code>BACKUP_RETENTION_DAYS</code> (default 14). Restore requires stopping the app and putting the database files back.</li>
                            <li>Docker data volume: back up <code>fortenlog_data</code> (or set <code>FORTENLOG_DATA_DIR</code> to a bind mount owned by UID/GID 65534).</li>
                        </ul>
                    </div>

                    <!-- TROUBLESHOOTING -->
                    <div class="doc-section" id="doc-troubleshooting">
                        <h2><span>🧭</span> Troubleshooting &amp; FAQ</h2>
                        <p class="section-lead">Common problems and where to look. All error messages are also visible in server logs (set <code>RUST_LOG=debug</code> for more detail).</p>

                        <h3>Ingestion</h3>
                        <ul>
                            <li><strong>401 on envelope/capture.</strong> Check that the API key matches the project in the URL for envelopes (<code>/api/:project_id/envelope/?sentry_key=...</code>), or that the capture payload contains a valid <code>api_key</code> at the top level / <code>properties.token</code>. For envelopes, any auth failure returns 401 with <code>Connection: close</code>.</li>
                            <li><strong>400 malformed envelope.</strong> Empty body, more than 50 lines, a line over 256 KB, or a Sentry event without type/value/message. Session-only heartbeat envelopes return 200 without creating an event row.</li>
                            <li><strong>413 / 429.</strong> Batch over 500 events returns 413; request body over 512 KB returns 413. 429 means a rate limit: per-IP 100 req/60 s, per project+IP 5 events/10 min and 10 events/24 h, or the ingestion queue is full (retry hint included). Identical fingerprinted events spam-protected after 50 per window are silently accepted with 200.</li>
                            <li><strong>Sentry SDK fails DSN validation.</strong> Sentry SDKs require a numeric project id segment. Use the <code>tunnel</code> option where the SDK supports it (JS, Electron), give the project a numeric ID, or reverse-proxy <code>/api/1/envelope/</code> to the real project. See each integration guide.</li>
                            <li><strong>Events stored but fields missing.</strong> PII keys (<code>password</code>, <code>token</code>, <code>secret</code>, <code>email</code>, <code>user_name</code>, <code>full_name</code>, <code>api_key</code>) are stripped recursively, and <code>/Users/</code>/<code>\Users\</code> paths are masked. Use a different property name if you need the value in analytics.</li>
                        </ul>

                        <h3>Dashboards &amp; analytics</h3>
                        <ul>
                            <li><strong>Chart is empty.</strong> Validate the widget selector: event name defaults to <code>["*"]</code>; conditions compare against normalized fields (<code>os</code>, <code>version</code>, <code>ram_bytes</code>, ...) or properties via <code>prop:&lt;key&gt;</code>/<code>$set:&lt;key&gt;</code>. A wrong property name or wrong type silently produces no rows.</li>
                            <li><strong>Analytics empty for "all projects".</strong> Analytics and metrics are always scoped to one concrete project; select a project. There is no cross-project analytics view.</li>
                            <li><strong>Counts look low after ~30 days.</strong> Old PostHog payloads are dropped and old IP/HWID masked after <code>compression_age_days</code>; event rows remain until retention/posthog retention deletes them (PostHog rows are kept at least 420 days).</li>
                            <li><strong>Dashboard access denied.</strong> Non-admin users can only access projects in their allowed list, and only edit dashboards they own. Check <strong>Users</strong> project assignments.</li>
                        </ul>

                        <h3>AI assistant</h3>
                        <ul>
                            <li><strong>429 monthly token budget exceeded.</strong> Raise or reset the monthly limit in AI Settings, or set it to <code>0</code> to disable the cap.</li>
                            <li><strong>Provider 401/404 or "model not found".</strong> Verify the base URL and format: OpenAI-compatible base URLs usually end with <code>/v1</code> (for example <code>https://api.synthetic.new/openai/v1</code>); Anthropic-compatible endpoints use <code>/v1/messages</code> with the Anthropic format. Use <strong>Test connection</strong> and refresh models from <code>/models</code>. CommandCode and OpenCode presets add their required headers automatically and are best tested with their preset base URLs.</li>
                            <li><strong>GitHub tools return "no repository linked".</strong> Set <code>owner/repo</code> on the project (Projects form) and optionally a GitHub token in AI Settings for private repos or higher rate limits.</li>
                            <li><strong>Proposal cannot be reverted.</strong> Revert is only available inside the rollback window (default 60 minutes) and only if the dashboard has not been overwritten by a later accepted change.</li>
                            <li><strong>Chats disappeared.</strong> History older than the configured TTL (default 24 hours, <code>0</code> = never expire) is hidden from the assistant context. Clear chat removes messages and rejects pending proposals; Delete chat removes the thread.</li>
                            <li><strong>No cache hits reported.</strong> Prompt caching depends on the provider supporting it and returning cached-token fields. For Anthropic-format requests FortenLog adds <code>cache_control</code> markers; OpenAI-compatible providers may cache prefixes automatically. Cached tokens still count toward usage where reported.</li>
                            <li><strong>504 Gateway Time-out (raw nginx HTML page) during a long answer.</strong> Nginx stops waiting after <code>proxy_read_timeout</code> (default 60s), but an AI request can wait up to <code>timeout_sec</code> (default 300s) per provider round and run several rounds. Add a dedicated location <code>location ^~ /api/ai/</code> with <code>proxy_read_timeout 600s; proxy_send_timeout 600s;</code> (as in <code>deployment/nginx.conf.template</code>) and reload the proxy. The UI now converts HTML error pages into a short readable message instead of showing raw HTML; you can also press <strong>Stop</strong> and retry, or lower <code>timeout_sec</code> / <code>max_tool_rounds</code> in AI Settings.</li>
                            <li><strong>Stopping a long generation.</strong> Press <strong>Stop</strong> in the composer; the server cancels the in-flight provider call, records <em>Generation stopped by user.</em> and returns any proposals already created. The chat can be used again immediately.</li>
                        </ul>

                        <h3>Operations</h3>
                        <ul>
                            <li><strong>Server does not start or data is not where expected.</strong> Check <code>FORTENLOG_DATA_DIR</code> first, then <code>FORTENLOG_DATABASE_URL</code> derivation. The data directory must be writable by the runtime user (UID 65534 in Docker; host bind mounts must be chowned to <code>65534:65534</code>).</li>
                            <li><strong>Admin panel returns 403.</strong> Check <code>FORTENLOG_ADMIN_ALLOWED_IPS</code>, and make sure your proxy IP range is in <code>FORTENLOG_TRUSTED_PROXIES</code> so client IPs are detected correctly.</li>
                            <li><strong>Login cookies not set over HTTPS.</strong> Set <code>FORTENLOG_PUBLIC_ORIGIN=https://your.domain</code> (or <code>FORTENLOG_COOKIE_SECURE=true</code>) and ensure the proxy forwards <code>X-Forwarded-Proto</code>.</li>
                            <li><strong>No email/webhook alerts arrive.</strong> Alert delivery is not implemented: Settings forms store configuration only, and uptime state changes are logged server-side (<code>[SYSTEM_ALERT]</code>).</li>
                            <li><strong>2FA / WebAuthn not usable.</strong> TOTP is not enforced at login and WebAuthn is a disabled mock unless <code>FORTENLOG_ALLOW_MOCK_WEBAUTHN=true</code>. Protect the admin account with a strong password and IP allowlist.</li>
                            <li><strong>Backup restore failed.</strong> Project snapshots must pass <code>PRAGMA integrity_check</code>; filenames must be plain <code>.db</code> names with only letters, digits, <code>_</code>, <code>-</code> and <code>.</code>. System restores use the SQLite backup API. For full disaster recovery stop the service and restore files from <code>deployment/backup.sh</code> archives.</li>
                            <li><strong>Disk growing quickly.</strong> Reduce retention (<code>retention_days</code>) or <code>compression_age_days</code>, run <strong>Optimize</strong> (VACUUM) from Storage, enable auto-purge with <code>max_storage_mb</code>, and check the <code>backups/</code> folder and backup retention limits.</li>
                            <li><strong>Slow server after many deletes.</strong> Run VACUUM per project or system-wide from <strong>Settings → Storage</strong>.</li>
                        </ul>
                    </div>

                </div>
            </div>
        </div>
    `;

    // Replace static localhost:3000 with the active browser host
    container.innerHTML = container.innerHTML
        .replace(/http:\/\/localhost:3000/g, window.location.origin)
        .replace(/localhost:3000/g, window.location.host);

    const tabs = Array.from(container.querySelectorAll('.docs-nav-btn'));
    const sections = Array.from(container.querySelectorAll('.doc-section'));
    const content = container.querySelector('.docs-content');

    const activateTab = (tabId, { updateHash = true, scroll = true } = {}) => {
        const targetTab = tabs.find(t => t.dataset.tab === tabId) ? tabId : 'quickstart';
        tabs.forEach(t => t.classList.toggle('active', t.dataset.tab === targetTab));
        sections.forEach(s => s.classList.toggle('active', s.id === `doc-${targetTab}`));
        if (updateHash && location.hash !== `#doc-${targetTab}`) {
            try {
                history.replaceState(null, '', `#doc-${targetTab}`);
            } catch (_) {
                // Ignore history failures (e.g. sandboxed frames)
            }
        }
        if (scroll) {
            // The view scrolls inside #view-content, not the window.
            if (typeof container.scrollTo === 'function') {
                container.scrollTo({ top: 0, behavior: 'smooth' });
            } else {
                container.scrollTop = 0;
            }
        }
        buildToc(targetTab);
    };

    // Build a per-section table of contents from h3 headings
    const buildToc = (tabId) => {
        const section = container.querySelector(`#doc-${tabId}`);
        if (!section) return;
        section.querySelectorAll('.docs-toc').forEach(el => el.remove());
        const headings = Array.from(section.querySelectorAll('h3'));
        if (headings.length < 2) return;
        const toc = document.createElement('nav');
        toc.className = 'docs-toc';
        toc.setAttribute('aria-label', 'Section contents');
        const title = document.createElement('div');
        title.className = 'docs-toc-title';
        title.textContent = 'On this page';
        toc.appendChild(title);
        headings.forEach((h, idx) => {
            if (!h.id) h.id = `docs-${tabId}-h3-${idx}`;
            const link = document.createElement('a');
            link.href = '#';
            link.className = 'toc-sub';
            link.textContent = h.textContent.trim();
            link.addEventListener('click', (e) => {
                e.preventDefault();
                h.scrollIntoView({ behavior: 'smooth', block: 'start' });
            });
            toc.appendChild(link);
        });
        const lead = section.querySelector('.section-lead');
        if (lead && lead.parentNode === section) {
            lead.insertAdjacentElement('afterend', toc);
        } else {
            const h2 = section.querySelector('h2');
            if (h2) h2.insertAdjacentElement('afterend', toc);
        }
    };

    tabs.forEach(tab => {
        tab.addEventListener('click', () => {
            activateTab(tab.dataset.tab);
            const search = container.querySelector('#docs-search');
            if (search && search.value) {
                // Keep filtered list visible but ensure the clicked tab is shown
                search.value = '';
                resetSearch();
            }
        });
    });

    // Cross-section deep links, e.g. data-docs-goto="overview"
    container.querySelectorAll('[data-docs-goto]').forEach(link => {
        link.addEventListener('click', (e) => {
            e.preventDefault();
            activateTab(link.dataset.docsGoto);
        });
    });

    // Deep link from URL hash (#doc-<tab>)
    const hashTab = (location.hash || '').replace(/^#doc-/, '');
    if (hashTab && tabs.some(t => t.dataset.tab === hashTab)) {
        activateTab(hashTab, { updateHash: false, scroll: false });
    } else {
        buildToc('quickstart');
    }

    // Search: filter sidebar buttons and hide empty groups
    const searchInput = container.querySelector('#docs-search');
    const groups = Array.from(container.querySelectorAll('.docs-sidebar-group'));

    function resetSearch() {
        tabs.forEach(t => { t.style.display = ''; });
        groups.forEach(g => { g.style.display = ''; });
    }

    const applySearch = () => {
        const query = (searchInput?.value || '').trim().toLowerCase();
        if (!query) {
            resetSearch();
            return;
        }
        tabs.forEach(t => {
            const text = t.textContent.toLowerCase();
            t.style.display = text.includes(query) ? '' : 'none';
        });
        // Hide a group when every button until the next group is hidden
        groups.forEach(group => {
            let node = group.nextElementSibling;
            let anyVisible = false;
            while (node && !node.classList.contains('docs-sidebar-group')) {
                if (node.classList.contains('docs-nav-btn') && node.style.display !== 'none') {
                    anyVisible = true;
                }
                node = node.nextElementSibling;
            }
            group.style.display = anyVisible ? '' : 'none';
        });
    };
    if (searchInput) {
        searchInput.addEventListener('input', applySearch);
    }

    // Ensure every code block has a header with a copy button
    container.querySelectorAll('.code-box').forEach(box => {
        const pre = box.querySelector('pre');
        if (!pre) return;
        if (!box.querySelector('.code-header')) {
            const header = document.createElement('div');
            header.className = 'code-header';
            const label = document.createElement('span');
            label.textContent = pre.dataset.label || 'Code';
            const btn = document.createElement('button');
            btn.className = 'copy-btn';
            btn.type = 'button';
            btn.setAttribute('data-copy-docs', 'true');
            btn.textContent = 'Copy';
            header.appendChild(label);
            header.appendChild(btn);
            box.insertBefore(header, pre);
        }
    });

    // Copy buttons use delegated listeners (no inline event attributes)
    container.querySelectorAll('[data-copy-docs]').forEach(btn => {
        btn.addEventListener('click', () => window.copyDocsText(btn));
    });
    container.querySelectorAll('[data-copy-dsn]').forEach(btn => {
        btn.addEventListener('click', () => window.copyDsnText(btn));
    });

    // Scroll-to-top button
    const topBtn = document.createElement('button');
    topBtn.type = 'button';
    topBtn.id = 'docs-top-btn';
    topBtn.className = 'docs-top-btn';
    topBtn.setAttribute('aria-label', 'Scroll to top');
    topBtn.textContent = '↑';
    topBtn.addEventListener('click', () => {
        if (typeof container.scrollTo === 'function') {
            container.scrollTo({ top: 0, behavior: 'smooth' });
        } else {
            container.scrollTop = 0;
        }
    });
    container.querySelector('.docs-container')?.appendChild(topBtn);

    const onScroll = () => {
        const visible = container.scrollTop > 400;
        topBtn.classList.toggle('visible', visible);
    };
    // Assign rather than addEventListener so re-rendering docs does not stack listeners.
    container.onscroll = onScroll;
    onScroll();

    // Populate project selector and DSN display
    const selector = container.querySelector('#docs-project-selector');
    const dsnDisplay = container.querySelector('#docs-dsn-display');
    const keySpans = container.querySelectorAll('.active-key');
    const projSpans = container.querySelectorAll('.active-project');

    // Store the raw DSN value separately to avoid reading masked innerText
    let currentFullDsn = '';

    const updatePlaceholders = (key, id) => {
        currentFullDsn = `${window.location.protocol}//${key}@${window.location.host}/${id}`;
        if (dsnDisplay) {
            dsnDisplay.textContent = currentFullDsn;
            // Store on element so copyDsnText can always read the real value
            dsnDisplay.dataset.fullDsn = currentFullDsn;
        }
        keySpans.forEach(s => { s.textContent = key; });
        projSpans.forEach(s => { s.textContent = id; });
    };

    const setPlaceholderState = () => {
        selector.innerHTML = '<option value="" disabled selected>No projects yet — create one under Projects</option>';
        selector.disabled = true;
        if (dsnDisplay) {
            const placeholder = `${window.location.protocol}//[API_KEY]@${window.location.host}/[PROJECT_ID]`;
            dsnDisplay.textContent = placeholder;
            dsnDisplay.dataset.fullDsn = placeholder;
        }
    };

    try {
        const { data: projects } = await api('/api/settings/projects');
        if (projects && projects.length > 0) {
            selector.innerHTML = projects
                .map(p => `<option value="${escapeAttr(p.id)}" data-key="${escapeAttr(p.api_key)}">${escapeHtml(p.name)} (${escapeHtml(p.id)})</option>`)
                .join('');
            selector.disabled = false;
            selector.addEventListener('change', () => {
                const opt = selector.options[selector.selectedIndex];
                if (opt && opt.dataset.key) updatePlaceholders(opt.dataset.key, opt.value);
            });
            const first = selector.options[0];
            updatePlaceholders(first.dataset.key, first.value);
        } else {
            setPlaceholderState();
        }
    } catch (err) {
        console.warn('Failed to load projects for documentation; showing placeholders', err);
        setPlaceholderState();
    }

    // Copy code block text
    window.copyDocsText = (btn) => {
        const pre = btn.closest('.code-box')?.querySelector('pre');
        if (!pre) return;
        navigator.clipboard.writeText(pre.innerText).then(() => {
            const orig = btn.innerText;
            btn.innerText = 'Copied!';
            btn.style.color = 'var(--success, #00b894)';
            btn.style.borderColor = 'var(--success, #00b894)';
            setTimeout(() => {
                btn.innerText = orig;
                btn.style.color = '';
                btn.style.borderColor = '';
            }, 1500);
        });
    };

    // Copy DSN — reads from data-fullDsn attribute, NOT innerText (avoids masked display bugs)
    window.copyDsnText = (btn) => {
        const display = document.getElementById('docs-dsn-display');
        const value = display?.dataset?.fullDsn || display?.textContent || '';
        if (!value || value.includes('[API_KEY]') || value.includes('[PROJECT_ID]')) return;
        navigator.clipboard.writeText(value).then(() => {
            const orig = btn.innerText;
            btn.innerText = 'Copied!';
            btn.style.color = 'var(--success, #00b894)';
            btn.style.borderColor = 'var(--success, #00b894)';
            setTimeout(() => {
                btn.innerText = orig;
                btn.style.color = '';
                btn.style.borderColor = '';
            }, 1500);
        });
    };
}
