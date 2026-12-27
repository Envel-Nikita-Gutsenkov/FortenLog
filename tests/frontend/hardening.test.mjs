// Self-contained frontend hardening checks (no dependencies).
// Run with: node tests/frontend/hardening.test.mjs

import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const uiDir = join(root, 'ui');
const jsDir = join(uiDir, 'js');

function walk(dir) {
    const out = [];
    for (const entry of readdirSync(dir)) {
        const full = join(dir, entry);
        if (statSync(full).isDirectory()) out.push(...walk(full));
        else out.push(full);
    }
    return out;
}

function listFiles(dir, ext) {
    return walk(dir).filter(f => f.endsWith(ext));
}

// --- 1. Test utils escaping ------------------------------------------------
globalThis.window = { location: { origin: 'http://localhost:4000' } };
const utilsSource = readFileSync(join(jsDir, 'utils.js'), 'utf8');
const utils = await import(
    'data:text/javascript;base64,' + Buffer.from(utilsSource, 'utf8').toString('base64')
);

const payload = '<img src=x onerror="alert(1)">';
const escaped = utils.escapeHtml(payload);
assert.equal(escaped, '&lt;img src=x onerror=&quot;alert(1)&quot;&gt;');
assert.ok(!escaped.includes('<img'), 'angle brackets must be escaped');
assert.equal(utils.escapeAttr(`" onmouseover="x`), '&quot; onmouseover=&quot;x');
assert.equal(utils.escapeHtml(undefined), '');
assert.equal(utils.escapeHtml(null), '');
assert.equal(utils.escapeHtml(`'&<>"`), '&#39;&amp;&lt;&gt;&quot;');

assert.equal(utils.safeUrl('javascript:alert(1)'), '');
assert.equal(utils.safeUrl('JaVaScRiPt:alert(1)'), '');
assert.equal(utils.safeUrl('data:text/html,<script>alert(1)</script>'), '');
assert.equal(utils.safeUrl('vbscript:msgbox(1)'), '');
assert.equal(utils.safeUrl('//evil.example/x'), 'http://evil.example/x');
assert.equal(utils.safeUrl('https://example.com/a?b=1'), 'https://example.com/a?b=1');
assert.equal(utils.safeUrl('/issues'), 'http://localhost:4000/issues');

// --- 2. Static CSP/XSS scans ----------------------------------------------
const thirdParty = new Set(['qrcode.min.js', 'chart.js', 'worldMapSvg.js']);
const ownJs = listFiles(jsDir, '.js').filter(f => !thirdParty.has(f.split('/').pop()));
const allJs = listFiles(jsDir, '.js');

const eventAttrNames = [
    'onclick', 'ondblclick', 'onchange', 'oninput', 'onsubmit', 'onreset',
    'onfocus', 'onblur', 'onmouseover', 'onmouseout', 'onmouseenter', 'onmouseleave',
    'onmousedown', 'onmouseup', 'onmousemove', 'onkeydown', 'onkeyup', 'onkeypress',
    'onload', 'onerror', 'onunload', 'onscroll', 'onresize', 'onselect',
    'ondragstart', 'ondragover', 'ondragenter', 'ondragleave', 'ondrop', 'ondragend',
    'oncontextmenu', 'onwheel', 'onpointerdown', 'onpointerup', 'ontouchstart', 'ontouchend',
    'onplay', 'onpause', 'oncanplay', 'oncopy', 'oncut', 'onpaste',
];
const inlineAttrRe = new RegExp(
    `(?<![.\\w])(${eventAttrNames.join('|')})\\s*=\\s*["'\`]`,
    'i'
);

for (const file of [...ownJs, join(uiDir, 'index.html')]) {
    const rel = relative(root, file);
    const src = readFileSync(file, 'utf8');
    const match = src.match(inlineAttrRe);
    assert.equal(match, null, `Inline event handler attribute found in ${rel}: ${match && match[0]}`);
}

// index.html must not contain any on* attribute at all (even unquoted).
const indexHtml = readFileSync(join(uiDir, 'index.html'), 'utf8');
const anyHtmlHandler = indexHtml.match(/\son[a-z]+\s*=/i);
assert.equal(anyHtmlHandler, null, `Inline HTML handler in index.html: ${anyHtmlHandler && anyHtmlHandler[0]}`);

// No eval / new Function / document.write / string timers in any frontend JS.
for (const file of allJs) {
    const rel = relative(root, file);
    const src = readFileSync(file, 'utf8');
    assert.equal(/\beval\s*\(/.test(src), false, `eval() found in ${rel}`);
    assert.equal(/new\s+Function\s*\(/.test(src), false, `new Function() found in ${rel}`);
    assert.equal(/\bFunction\s*\(\s*["'`]/.test(src), false, `Function(string) constructor found in ${rel}`);
    assert.equal(/document\.write\s*\(/.test(src), false, `document.write() found in ${rel}`);
    assert.equal(/(?:setTimeout|setInterval)\s*\(\s*["'`]/.test(src), false, `String timer found in ${rel}`);
}

// Third-party libraries must have no eval-like constructs either.
for (const name of ['chart.js', 'qrcode.min.js']) {
    const src = readFileSync(join(jsDir, name), 'utf8');
    assert.equal(/\beval\s*\(/.test(src), false, `eval() found in third-party ${name}`);
    assert.equal(/new\s+Function\s*\(/.test(src), false, `new Function() found in third-party ${name}`);
    assert.equal(/document\.write\s*\(/.test(src), false, `document.write() found in third-party ${name}`);
}

// WorldMap must not inject a <style> block from JS anymore.
const componentsSrc = readFileSync(join(jsDir, 'components.js'), 'utf8');
assert.equal(/<style[\s>]/.test(componentsSrc), false, 'components.js still injects a <style> block');
const componentsCss = readFileSync(join(uiDir, 'css', 'components.css'), 'utf8');
assert.ok(componentsCss.includes('#world-map'), 'WorldMap CSS rules must live in css/components.css');

// Key views should import/use the shared escaping helpers.
for (const relView of [
    'views/issues.js', 'views/detail.js', 'views/api_keys.js', 'views/explore.js',
    'views/analytics.js', 'views/audit.js', 'views/projects.js', 'views/users.js',
    'views/performance.js', 'views/storage.js', 'views/settings.js', 'views/uptime.js',
    'views/dashboard_builder.js', 'views/dashboard/WidgetDOM.js',
    'views/dashboard/WidgetModal.js', 'components.js', 'app.js',
]) {
    const src = readFileSync(join(jsDir, relView), 'utf8');
    assert.ok(/\bescapeHtml\b/.test(src), `${relView} should use escapeHtml for dynamic values`);
}

// API key UI must send the state-changing header and cover the new routes/actions.
const apiKeysSrc = readFileSync(join(jsDir, 'views', 'api_keys.js'), 'utf8');
assert.ok(apiKeysSrc.includes("'X-FortenLog-Request': 'true'"), 'api_keys.js must send X-FortenLog-Request');
assert.ok(apiKeysSrc.includes('/api/system/api-keys'), 'api_keys.js must use the api-keys endpoint');
assert.ok(apiKeysSrc.includes('/rotate'), 'api_keys.js must support rotation');
for (const scope of [
    'projects:read', 'issues:read', 'issues:write', 'events:read',
    'stats:read', 'analytics:read', 'sessions:read', 'uptime:read', 'releases:read',
]) {
    assert.ok(apiKeysSrc.includes(scope), `api_keys.js missing scope ${scope}`);
}
for (const preset of ['Read Only', 'Read &amp; Write', 'Custom']) {
    assert.ok(apiKeysSrc.includes(preset), `api_keys.js missing preset ${preset}`);
}
assert.ok(/PUT/.test(apiKeysSrc) && /DELETE/.test(apiKeysSrc), 'api_keys.js must support edit and revoke');

console.log(`Frontend hardening checks passed (${ownJs.length} own JS files scanned).`);
