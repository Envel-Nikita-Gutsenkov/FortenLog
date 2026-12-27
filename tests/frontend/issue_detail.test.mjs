// Regression checks for the issue detail view and its events API.
// Run with: node tests/frontend/issue_detail.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const detail = readFileSync(join(root, 'ui', 'js', 'views', 'detail.js'), 'utf8');
const query = readFileSync(join(root, 'src', 'handlers', 'issues', 'query.rs'), 'utf8');

// Tabs expected on the issue detail page.
for (const tab of ['highlights', 'stacktrace', 'breadcrumbs', 'tags', 'context', 'events', 'users', 'json']) {
    assert.ok(detail.includes(`'${tab}'`), `detail.js must support the ${tab} tab`);
}

// Event navigator, filters and stack/breadcrumb controls must be wired via data-action attributes.
for (const action of [
    'event-prev', 'event-next', 'copy-event-id', 'reset-filters',
    'stack-order', 'stack-toggle', 'bc-level', 'bc-order', 'bc-data-toggle',
    'json-toggle', 'copy-json', 'filter-ip', 'load-more-events',
]) {
    assert.ok(detail.includes(`data-action="${action}"`), `detail.js must render data-action="${action}"`);
}

// Filters must map onto the query parameters supported by the backend.
for (const filter of ['search', 'environment', 'release', 'os', 'browser', 'region', 'event_type', 'ip']) {
    assert.ok(detail.includes(`${filter}:`), `detail.js initial filters must include ${filter}`);
    assert.ok(query.includes(`${filter}: Option<String>`), `IssueEventsQuery must accept ${filter}`);
}

// Backend response shape used by the detail view.
for (const key of ['"events"', '"total"', '"all_total"', '"has_more"', '"facets"']) {
    assert.ok(query.includes(key), `events API response must include ${key}`);
}

// Affected users include an extracted user identity from payload.
assert.ok(query.includes('"/user/email"') && query.includes('"user": user_identity'), 'get_issue_users must expose user identity');

// Dynamic HTML in detail.js must go through escaping helpers.
assert.ok(/\bescapeHtml\s*\(/.test(detail) && /\bescapeAttr\s*\(/.test(detail), 'detail.js must escape dynamic HTML');

console.log('Issue detail checks passed.');
