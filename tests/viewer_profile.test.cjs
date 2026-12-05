const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { test } = require('node:test');

// Exercise the injected selector without logging in to Instagram.
const template = readFileSync(require('node:path').join(__dirname, '../src/mods/js_end.rs'), 'utf8');
const start = template.indexOf('  function findSidebarNavButton(kind)');
const end = template.indexOf('  function extractNumericBadgeFromElement', start);
const select = new Function('document', 'findNativeInstagramSidebar', 'IG_RESERVED_PATHS',
  template.slice(start, end).replaceAll('{{', '{').replaceAll('}}', '}') +
  '\nreturn findSidebarNavButton("profile");');

function link(href, {label = '', image = true} = {}) {
  const attrs = { href, 'aria-label': label };
  return {
    getAttribute: (name) => attrs[name] || null,
    querySelector: (selector) => selector === 'img' && image ? {} : null,
    textContent: '',
  };
}
const scope = (...links) => ({querySelectorAll: () => links});
const reserved = new Set(['direct', 'reels', 'explore']);

test('does not mistake a feed or DM avatar for the viewer when the sidebar is missing', () => {
  const other = link('/another_user/');
  assert.equal(select(scope(other), () => null, reserved), null);
});

test('keeps a unique compact sidebar avatar and ignores reserved routes', () => {
  const own = link('/my_account/');
  assert.equal(select(scope(link('/other/')), () => scope(link('/direct/'), own), reserved), own);
});

test('prefers the explicitly labeled profile over a suggestions avatar', () => {
  const own = link('/my_account/', {label: 'Perfil', image: false});
  assert.equal(select(scope(), () => scope(link('/other/'), own), reserved), own);
});

test('does not guess between conflicting sidebar candidates', () => {
  assert.equal(select(scope(), () => scope(link('/a/'), link('/b/')), reserved), null);
});
