// Regression checks for the optional password generator in admin user modals.
// Run with: node tests/frontend/users_passgen.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { generatePassword } from '../../ui/js/utils.js';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const users = readFileSync(join(root, 'ui', 'js', 'views', 'users.js'), 'utf8');
const css = readFileSync(join(root, 'ui', 'css', 'components.css'), 'utf8');

// Generated passwords must satisfy the server policy on every draw.
const seen = new Set();
for (let i = 0; i < 200; i++) {
    const pwd = generatePassword();
    assert.ok(pwd.length >= 12, 'generated password must be at least 12 chars');
    assert.ok(/[A-Z]/.test(pwd), 'generated password must contain uppercase');
    assert.ok(/[a-z]/.test(pwd), 'generated password must contain lowercase');
    assert.ok(/[0-9]/.test(pwd), 'generated password must contain a digit');
    assert.ok(/[^A-Za-z0-9]/.test(pwd), 'generated password must contain a symbol');
    assert.ok(!/\s/.test(pwd), 'generated password must not contain whitespace');
    seen.add(pwd);
}
assert.ok(seen.size > 190, 'generated passwords must be random');
assert.equal(generatePassword(4).length, 12, 'length must be clamped to the 12-char minimum');
assert.equal(generatePassword(32).length, 32, 'custom length must be respected');

// Generator is optional: wired to both Create User and Reset Password modals.
assert.ok(/import \{[^}]*generatePassword[^}]*\} from '\.\.\/utils\.js'/.test(users), 'users.js must import generatePassword');
assert.ok(/id="btn-gen-password"/.test(users), 'create-user modal must offer a Generate button');
assert.ok(/id="btn-gen-reset-password"/.test(users), 'reset-password modal must offer a Generate button');
assert.ok(/wirePasswordGenerator\(content, 'add-password', 'btn-gen-password'\)/.test(users), 'create-user generator must be wired');
assert.ok(/wirePasswordGenerator\(content, 'reset-user-password', 'btn-gen-reset-password'\)/.test(users), 'reset-password generator must be wired');
assert.ok(/\.pwd-field/.test(css) && /\.pwd-gen-btn/.test(css), 'password field styles must exist');

console.log('users_passgen.test.mjs: OK');
