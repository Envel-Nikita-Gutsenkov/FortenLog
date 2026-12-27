// Regression checks for the AI Assistant view and agent prompt.
// Run with: node tests/frontend/ai_view.test.mjs

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, '..', '..');
const ai = readFileSync(join(root, 'ui', 'js', 'views', 'ai.js'), 'utf8');
const css = readFileSync(join(root, 'ui', 'css', 'views.css'), 'utf8');
const prompt = readFileSync(join(root, 'src', 'handlers', 'ai', 'context.rs'), 'utf8');

// Optimistic send: the user bubble is pushed and rendered before the POST resolves.
const sendStart = ai.indexOf('async function sendMessage');
const sendEnd = ai.indexOf('async function proposalAction');
assert.ok(sendStart > 0 && sendEnd > sendStart, 'sendMessage must exist before proposalAction');
const sendBody = ai.slice(sendStart, sendEnd);
const optimisticAt = sendBody.indexOf('pending: true');
const renderAt = sendBody.indexOf('renderAll();', optimisticAt);
const postAt = sendBody.indexOf('/messages');
assert.ok(optimisticAt > 0, 'sendMessage must add an optimistic user message');
assert.ok(renderAt > optimisticAt, 'optimistic message must be rendered immediately');
assert.ok(postAt > renderAt, 'POST /messages must happen after the optimistic render');

// Live progress while the blocking POST runs: polling the chat and cleaning up on finish/failure.
assert.ok(/function startChatPolling/.test(ai), 'ai.js must poll the chat while the agent works');
assert.ok(/function stopChatPolling/.test(ai), 'ai.js must stop polling');
assert.ok(/startChatPolling\(chatId\)/.test(sendBody), 'sendMessage must start polling');
assert.ok(/stopChatPolling\(chatId\)/.test(sendBody), 'sendMessage must stop polling');
assert.ok(/m\.id !== optimisticId/.test(sendBody), 'failed sends must remove the optimistic bubble');

// Timeline: assistant tool_calls and tool results render as agent steps.
assert.ok(/function buildTimeline/.test(ai), 'ai.js must build a message/tool-step timeline');
assert.ok(/m\.role === 'tool'/.test(ai) && /tool_call_id/.test(ai), 'timeline must match tool results to calls');
assert.ok(/ai-agent-steps/.test(ai) && /Agent activity/.test(ai), 'timeline must render a collapsible agent activity group');
assert.ok(/stepStatusOfContent/.test(ai), 'tool errors must be classified from tool result content');
assert.ok(!/\sonclick=/.test(ai), 'ai.js must use delegated listeners, not inline handlers');

// Full-height chat layout CSS.
assert.ok(/\.ai-shell\s*\{[^}]*flex:\s*1/.test(css), 'ai-shell must fill the view height');
assert.ok(/grid-template-rows:\s*minmax\(0,\s*1fr\)/.test(css), 'ai-layout must stretch both panels');
assert.ok(/\.ai-messages\s*\{[^}]*flex:\s*1[^}]*overflow-y:\s*auto/.test(css), 'messages list must be the scrolling flex region');
assert.ok(!/max-height:\s*62vh/.test(css), 'old capped message height must be removed');
assert.ok(/\.ai-agent-steps\s*\{/.test(css), 'agent step group must be styled');

// Agent prompt: explicit multi-step planning guidance, kept in the static cached prefix.
assert.ok(/const BASE_SYSTEM_PROMPT/.test(prompt), 'base system prompt must remain a static constant');
assert.ok(/form a short plan/i.test(prompt), 'system prompt must instruct the agent to plan multi-part tasks');
assert.ok(/step by step/i.test(prompt), 'system prompt must instruct the agent to execute step by step');

console.log('AI view checks passed.');
