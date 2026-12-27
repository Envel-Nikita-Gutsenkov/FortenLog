// Regression checks for the Analytics & Insights view.
// Run with: node tests/frontend/analytics_view.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const src = readFileSync(join(root, 'ui', 'js', 'views', 'analytics.js'), 'utf8');

// Analytics must only be rendered for a concrete project, never aggregated for "all".
assert.ok(/projectId === 'all'/.test(src), 'analytics.js must guard against the All Projects selection');
assert.ok(/renderProjectGate/.test(src), 'analytics.js must render a per-project selector gate');
assert.ok(/window\.switchProject/.test(src), 'gate must switch to the chosen project');

// Shares must be shown as percentages, not raw counts as the primary value.
assert.ok(/formatShare\(/.test(src), 'analytics.js must compute percentage shares');
assert.ok(/analytics-event-pct/.test(src), 'telemetry event cards must show a percentage');

// Regional section must not claim IP-based geolocation.
assert.ok(!/By IP/i.test(src), 'analytics.js must not label region data as By IP');

// Dynamic values must be escaped.
assert.ok(/\bescapeHtml\s*\(/.test(src), 'analytics.js must escape dynamic HTML');
assert.ok(/\bescapeAttr\s*\(/.test(src), 'analytics.js must escape dynamic attributes');

// Electron must not be presented as an operating system in backend normalization.
const utils = readFileSync(join(root, 'src', 'handlers', 'ingest', 'utils.rs'), 'utf8');
assert.ok(/os_str\.contains\("electron"\)/.test(utils), 'normalize_os must reject Electron as an OS');

console.log('Analytics view checks passed.');
