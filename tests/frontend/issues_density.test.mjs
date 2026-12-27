// Regression checks for issue list display density modes.
// Run with: node tests/frontend/issues_density.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const issuesJs = readFileSync(join(root, 'ui', 'js', 'views', 'issues.js'), 'utf8');
const viewsCss = readFileSync(join(root, 'ui', 'css', 'views.css'), 'utf8');

for (const density of ['comfortable', 'compact', 'ultra']) {
    assert.ok(
        issuesJs.includes(`data-density="${density}"`),
        `issues.js must offer the ${density} density option`
    );
    assert.ok(
        issuesJs.includes('issue-density-${density}'),
        'issues.js must apply the density class to the list container'
    );
}

assert.ok(issuesJs.includes('fortenlog_issues_density'), 'density choice must be persisted');
assert.ok(issuesJs.includes('localStorage'), 'density should survive reloads via localStorage');
assert.ok(issuesJs.includes('class="issue-status-dot'), 'status dot should be rendered for compact modes');

for (const cls of [
    '.issue-density-compact .issue-table td',
    '.issue-density-compact .issue-meta',
    '.issue-density-ultra .issue-table td',
    '.issue-density-ultra .issue-culprit',
    '.issue-density-ultra .issue-title',
    '.density-switch',
]) {
    assert.ok(viewsCss.includes(cls), `views.css missing density rule: ${cls}`);
}

// Ultra rows must stay single-line: title ellipsis and no wrapping.
assert.ok(
    /\.issue-density-ultra \.issue-title\s*\{[^}]*white-space:\s*nowrap[^}]*text-overflow:\s*ellipsis/.test(viewsCss),
    'ultra density title should truncate with ellipsis on one line'
);

console.log('Issues density checks passed (comfortable, compact, ultra).');
