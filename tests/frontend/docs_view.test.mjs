// Regression checks for the Documentation view scrolling and template escaping.
// Run with: node tests/frontend/docs_view.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const docs = readFileSync(join(root, 'ui', 'js', 'views', 'docs.js'), 'utf8');
const layoutCss = readFileSync(join(root, 'ui', 'css', 'layout.css'), 'utf8');

// The shell placeholder ${PORT} lives inside a JS template literal; it must stay escaped
// or renderDocs throws ReferenceError: PORT is not defined before rendering anything.
assert.ok(!/(?<!\\)\$\{PORT\}/.test(docs), 'docs.js must not interpolate ${PORT} in the HTML template');
assert.ok(docs.includes('\\${PORT}'), 'docs.js must render a literal ${PORT} in the compose note');

// The app scrolls inside #view-content, not the window. Tab switches and the
// "scroll to top" button must operate on that scroll container.
const activateStart = docs.indexOf('const activateTab');
assert.ok(activateStart > 0, 'activateTab must exist');
assert.ok(!/window\.scrollTo/.test(docs), 'docs.js must scroll #view-content instead of window');
assert.ok(/container\.scrollTo\(\{ top: 0/.test(docs), 'tab switch must reset the view scroll');
assert.ok(/container\.scrollTop > 400/.test(docs), 'scroll-to-top visibility must watch container.scrollTop');
assert.ok(/container\.onscroll = onScroll/.test(docs), 'docs must not stack scroll listeners across renders');

// Scrolling the docs sidebar must not chain into page scrolling.
assert.ok(/\.docs-sidebar\s*\{[^}]*overscroll-behavior:\s*contain/.test(docs), 'docs sidebar must contain overscroll');

// The app's secondary sub-navigation must scroll on short screens instead of clipping.
const secondaryRule = layoutCss.match(/\.sidebar-secondary\s*\{([^}]*)\}/);
assert.ok(secondaryRule, '.sidebar-secondary rule must exist');
assert.ok(/overflow-y:\s*auto/.test(secondaryRule[1]), 'sidebar-secondary must scroll vertically');
assert.ok(/min-height:\s*0/.test(secondaryRule[1]), 'sidebar-secondary must allow flex shrink');
assert.ok(/overscroll-behavior:\s*contain/.test(secondaryRule[1]), 'sidebar-secondary must contain overscroll');

console.log('docs_view.test.mjs: OK');
