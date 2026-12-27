// Unit tests for the Custom Dashboard Builder localization (RU/EN).
// Run with: node tests/frontend/i18n.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
    getLang,
    normalizeLangValue,
    setLang,
    t,
    chartLabel,
    localizedQueryTypes
} from '../../ui/js/views/dashboard/i18n.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');

// --- Dictionaries must stay in sync -----------------------------------------
const source = readFileSync(join(root, 'ui', 'js', 'views', 'dashboard', 'i18n.js'), 'utf8');
const match = source.match(/const STRINGS = (\{[\s\S]*?\n\});/);
assert.ok(match, 'i18n.js must expose a STRINGS dictionary literal');
const strings = new Function(`return ${match[1]};`)();

const ruKeys = Object.keys(strings.ru).sort();
const enKeys = Object.keys(strings.en).sort();
assert.deepEqual(ruKeys, enKeys, 'RU and EN dictionaries must define the same keys');

for (const dict of [strings.ru, strings.en]) {
    for (const [key, value] of Object.entries(dict)) {
        assert.equal(typeof value, 'string', `value for ${key} must be a string`);
        assert.ok(value.trim().length > 0, `value for ${key} must not be empty`);
    }
}

// --- Language resolution -----------------------------------------------------
assert.equal(normalizeLangValue('EN'), 'en');
assert.equal(normalizeLangValue('ru-RU'), 'ru');
assert.equal(normalizeLangValue('de'), 'en');
assert.equal(getLang(), 'en', 'default language without storage must be en');

setLang('en');
assert.equal(getLang(), 'en', 'setLang must switch the active language');

// --- Translation lookup and interpolation ------------------------------------
assert.equal(t('builder.title', {}, 'ru'), 'Конструктор дашбордов');
assert.equal(t('builder.title', {}, 'en'), 'Custom Dashboard Builder');
assert.equal(t('builder.configLoad', {}, 'ru'), 'Загрузить');
assert.equal(t('builder.configLoad', {}, 'en'), 'Load');
assert.equal(
    t('widget.formulaPrefix', { formula: 'a + b' }, 'ru'),
    'Формула: a + b',
    't() must interpolate named variables'
);
assert.equal(t('definitely.missing.key', {}, 'ru'), 'definitely.missing.key', 'unknown keys must fall back to the key');
assert.ok(!t('builder.title', {}, 'ru').includes('...'), 'translations must not expose fallback ellipsis');

// --- Chart and query-type labels ---------------------------------------------
assert.equal(chartLabel('doughnut', 'ru'), 'Кольцевая диаграмма');
assert.equal(chartLabel('doughnut', 'en'), 'Doughnut chart');
const queryTypesRu = localizedQueryTypes('ru');
assert.ok(queryTypesRu.length > 0, 'localizedQueryTypes must return localized entries');
for (const lang of ['ru', 'en']) {
    for (const item of localizedQueryTypes(lang)) {
        assert.ok(typeof item.name === 'string' && item.name.trim().length > 0,
            `query type ${item.id} must have a ${lang} label`);
        assert.ok(!item.name.startsWith('queryType.'), `query type ${item.id} must be translated (${lang})`);
    }
}

console.log('Dashboard i18n checks passed.');
