// Claude's eyes in a page, for Sail's tools for Claude (MCP). It runs in
// Sail's own world: the page cannot see it, nor change what it reads.
// Every call brings this file, which defines `__sailClaude` once for each
// document; a `ref_N` names the same element until the page goes.
if (!window.__sailClaude) {
    window.__sailClaude = (() => {
        const refs = new Map();
        const known = new WeakMap();
        let next = 1;

        const refOf = (element) => {
            let ref = known.get(element);
            if (!ref) {
                ref = `ref_${next++}`;
                known.set(element, ref);
                refs.set(ref, new WeakRef(element));
            }
            return ref;
        };

        const byRef = (ref) => refs.get(ref)?.deref() ?? null;

        const clean = (text, limit = 160) => {
            const flat = String(text ?? '').replace(/\s+/g, ' ').trim();
            return flat.length > limit ? `${flat.slice(0, limit - 1)}…` : flat;
        };

        const quoted = (text) => `"${text.replace(/"/g, '\\"')}"`;

        const SKIP = new Set(['script', 'style', 'noscript', 'template', 'head', 'meta', 'link', 'title']);

        const hidden = (element) => {
            if (element.hidden || element.getAttribute('aria-hidden') === 'true') return true;
            const style = getComputedStyle(element);
            return style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse';
        };

        // What a node shows: an open shadow root's content, a slot's
        // assigned nodes, otherwise its children.
        const kids = (node) => {
            if (node.localName === 'slot') {
                const assigned = node.assignedNodes({ flatten: true });
                if (assigned.length) return assigned;
            }
            return [...(node.shadowRoot ?? node).childNodes];
        };

        const INPUT_ROLES = {
            button: 'button', submit: 'button', reset: 'button', image: 'button', file: 'button', color: 'button',
            checkbox: 'checkbox', radio: 'radio', range: 'slider', number: 'spinbutton', search: 'searchbox',
            hidden: null,
        };

        const roleOf = (element) => {
            const written = element.getAttribute('role');
            if (written && written.trim()) return written.trim().split(/\s+/)[0];
            switch (element.localName) {
                case 'a': case 'area': return element.hasAttribute('href') ? 'link' : null;
                case 'button': case 'summary': return 'button';
                case 'input': {
                    const type = (element.getAttribute('type') || 'text').toLowerCase();
                    if (type in INPUT_ROLES) return INPUT_ROLES[type];
                    return element.hasAttribute('list') ? 'combobox' : 'textbox';
                }
                case 'select': return element.multiple || element.size > 1 ? 'listbox' : 'combobox';
                case 'option': return 'option';
                case 'textarea': return 'textbox';
                case 'h1': case 'h2': case 'h3': case 'h4': case 'h5': case 'h6': return 'heading';
                case 'img': return element.getAttribute('alt') === '' ? null : 'img';
                case 'svg': return element.getAttribute('aria-label') ? 'img' : null;
                case 'nav': return 'navigation';
                case 'main': return 'main';
                case 'header': return element.closest('article, aside, main, nav, section') ? null : 'banner';
                case 'footer': return element.closest('article, aside, main, nav, section') ? null : 'contentinfo';
                case 'aside': return 'complementary';
                case 'form': return 'form';
                case 'section': return element.hasAttribute('aria-label') || element.hasAttribute('aria-labelledby') ? 'region' : null;
                case 'article': return 'article';
                case 'ul': case 'ol': return 'list';
                case 'li': return 'listitem';
                case 'table': return 'table';
                case 'tr': return 'row';
                case 'th': return 'columnheader';
                case 'td': return 'cell';
                case 'dialog': return 'dialog';
                case 'details': return 'group';
                case 'iframe': return 'iframe';
                case 'video': return 'video';
                case 'audio': return 'audio';
            }
            return element.isContentEditable && element.hasAttribute('contenteditable') ? 'textbox' : null;
        };

        const INTERACTIVE = new Set([
            'link', 'button', 'textbox', 'searchbox', 'checkbox', 'radio', 'combobox', 'listbox', 'option',
            'slider', 'spinbutton', 'switch', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'treeitem',
        ]);
        // Roles whose name is their text: their insides are not listed again.
        const NAMED_BY_TEXT = new Set([
            'link', 'button', 'heading', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option',
            'switch', 'treeitem', 'columnheader',
        ]);

        const nameOf = (element, role) => {
            const by = element.getAttribute('aria-labelledby');
            if (by) {
                const text = clean(by.split(/\s+/).map((id) => element.ownerDocument.getElementById(id)?.innerText ?? '').join(' '));
                if (text) return text;
            }
            const label = clean(element.getAttribute('aria-label'));
            if (label) return label;
            if (element.labels?.length) {
                const text = clean([...element.labels].map((label) => label.innerText).join(' '));
                if (text) return text;
            }
            if (['img', 'area'].includes(element.localName) || (element.localName === 'input' && element.type === 'image')) {
                const alt = clean(element.getAttribute('alt'));
                if (alt) return alt;
            }
            if (element.localName === 'input' && ['submit', 'button', 'reset'].includes(element.type) && element.value) {
                return clean(element.value);
            }
            if (NAMED_BY_TEXT.has(role)) {
                const text = clean(element.innerText || element.textContent);
                if (text) return text;
            }
            return clean(element.getAttribute('placeholder')) || clean(element.getAttribute('title'));
        };

        const details = (element, role) => {
            const parts = [];
            if (role === 'heading') {
                parts.push(`level=${element.localName.match(/^h(\d)$/)?.[1] ?? element.getAttribute('aria-level') ?? 2}`);
            }
            if (role === 'link') {
                const href = element.getAttribute('href');
                if (href && !href.trim().toLowerCase().startsWith('javascript:')) parts.push(`href=${clean(element.href, 140)}`);
            }
            if (['textbox', 'searchbox', 'combobox', 'spinbutton', 'slider', 'listbox'].includes(role)) {
                if (element.localName === 'input' && element.type === 'password') {
                    // A password never leaves the page.
                    parts.push('password');
                } else if (element.localName === 'select') {
                    const chosen = [...element.selectedOptions].map((option) => option.text).join(', ');
                    if (chosen) parts.push(`value=${quoted(clean(chosen, 80))}`);
                } else if ('value' in element && element.value) {
                    parts.push(`value=${quoted(clean(element.value, 80))}`);
                } else if (element.isContentEditable && element.innerText.trim()) {
                    parts.push(`value=${quoted(clean(element.innerText, 80))}`);
                }
            }
            if (['checkbox', 'radio', 'switch'].includes(role)) {
                const on = 'checked' in element ? element.checked : element.getAttribute('aria-checked') === 'true';
                parts.push(on ? 'checked' : 'unchecked');
            }
            if (element.disabled || element.getAttribute('aria-disabled') === 'true') parts.push('disabled');
            const expanded = element.getAttribute('aria-expanded');
            if (expanded) parts.push(expanded === 'true' ? 'expanded' : 'collapsed');
            if (element.required) parts.push('required');
            if (element === element.ownerDocument.activeElement && element !== element.ownerDocument.body) parts.push('focused');
            if (role === 'iframe' && element.src) parts.push(`src=${clean(element.src, 120)}`);
            return parts.join(' ');
        };

        // Where an element is, in the screenshot's pixels (the screenshot
        // is the visible part, at most 1280 pixels wide); off screen says so.
        const SHOT_WIDTH = 1280;
        const shotScale = () => Math.min(1, SHOT_WIDTH / Math.max(1, innerWidth));
        const place = (element) => {
            const rect = element.getBoundingClientRect();
            const x = rect.left + rect.width / 2;
            const y = rect.top + rect.height / 2;
            if (x < 0 || y < 0 || x > innerWidth || y > innerHeight) return 'off screen';
            const scale = shotScale();
            return `at (${Math.round(x * scale)}, ${Math.round(y * scale)})`;
        };

        const header = () => [
            `Page: ${clean(document.title, 200) || '(no title)'}`,
            `Address: ${location.href}`,
            `Viewport: ${innerWidth}×${innerHeight}, scrolled to ${Math.round(scrollX)},${Math.round(scrollY)} of ${document.documentElement.scrollWidth}×${document.documentElement.scrollHeight}`,
        ];

        // Lines up to `limit` characters; past it, a note and nothing more.
        const writer = (limit) => {
            const lines = [];
            let size = 0;
            let full = false;
            return {
                get full() { return full; },
                add(line) {
                    if (full) return;
                    if (size + line.length + 1 > limit) {
                        full = true;
                        lines.push(`[Cut at ${limit} characters: ask for more with max_chars, or use filter interactive.]`);
                        return;
                    }
                    size += line.length + 1;
                    lines.push(line);
                },
                text: () => lines.join('\n'),
            };
        };

        const tree = (interactive, limit) => {
            const out = writer(limit);
            const walk = (node, depth) => {
                for (const child of kids(node)) {
                    if (out.full) return;
                    if (child.nodeType === Node.TEXT_NODE) {
                        // A label's words are already its field's name.
                        if (!interactive && !(node.localName === 'label' && node.control)) {
                            const text = clean(child.textContent, 300);
                            if (text) out.add(`${'  '.repeat(depth)}- text ${quoted(text)}`);
                        }
                        continue;
                    }
                    if (child.nodeType !== Node.ELEMENT_NODE || SKIP.has(child.localName) || hidden(child)) continue;
                    const role = roleOf(child);
                    let inner = depth;
                    if (role && (!interactive || INTERACTIVE.has(role))) {
                        const name = nameOf(child, role);
                        const more = details(child, role);
                        out.add(`${'  '.repeat(depth)}- ${role}${name ? ` ${quoted(name)}` : ''} [${refOf(child)}]${more ? ` ${more}` : ''}`);
                        if (!interactive) {
                            inner = depth + 1;
                            if (NAMED_BY_TEXT.has(role) && name) continue;
                        }
                    }
                    if (child.localName === 'iframe') {
                        try {
                            const inside = child.contentDocument?.body;
                            if (inside) walk(inside, inner);
                        } catch (_) {
                            // Another site's frame: closed to the page, and to Sail.
                        }
                        continue;
                    }
                    walk(child, inner);
                }
            };
            walk(document.body ?? document.documentElement, 0);
            return [...header(), '', out.text() || '(nothing visible)'].join('\n');
        };

        const find = (query, most = 20) => {
            const words = clean(query, 200).toLowerCase().split(' ').filter(Boolean);
            if (!words.length) return 'Nothing to look for.';
            const found = [];
            const seen = new Set();
            const take = (element, line) => {
                if (seen.has(element) || found.length >= most) return;
                seen.add(element);
                found.push(`- ${line} [${refOf(element)}] ${place(element)}`);
            };
            const visit = (node) => {
                for (const child of kids(node)) {
                    if (found.length >= most) return;
                    if (child.nodeType !== Node.ELEMENT_NODE || SKIP.has(child.localName) || hidden(child)) continue;
                    const role = roleOf(child);
                    if (role) {
                        const name = nameOf(child, role);
                        const looked = [role, name, child.getAttribute('placeholder'), child.getAttribute('title'),
                            child.getAttribute('name'), child.id, child.getAttribute('href')].join(' ').toLowerCase();
                        if (words.every((word) => looked.includes(word))) {
                            take(child, `${role}${name ? ` ${quoted(name)}` : ''}`);
                        }
                    }
                    if (child.localName === 'iframe') {
                        try {
                            const inside = child.contentDocument?.body;
                            if (inside) visit(inside);
                        } catch (_) { /* another site's frame */ }
                        continue;
                    }
                    visit(child);
                }
            };
            visit(document.body ?? document.documentElement);
            // Then the words in the page's text, by the element holding them
            // (the words in one piece of text, not spread over a whole box).
            if (found.length < most && document.body) {
                const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
                while (found.length < most && walker.nextNode()) {
                    const own = clean(walker.currentNode.textContent, 300).toLowerCase();
                    if (!own || !words.every((word) => own.includes(word))) continue;
                    const holder = walker.currentNode.parentElement;
                    if (!holder || seen.has(holder) || SKIP.has(holder.localName) || hidden(holder)) continue;
                    take(holder, `text ${quoted(clean(holder.innerText || own, 160))}`);
                }
            }
            const lines = header();
            lines.push('');
            lines.push(found.length ? found.join('\n') : `Nothing matches ${quoted(clean(query, 80))}.`);
            return lines.join('\n');
        };

        // The page's text, its main content first.
        const text = () => {
            const body = document.body?.innerText ?? '';
            const main = [...document.querySelectorAll('main, [role="main"], article')]
                .map((element) => element.innerText ?? '')
                .sort((a, b) => b.length - a.length)[0] ?? '';
            const tidy = (words) => words.replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
            let content = tidy(body);
            if (main.trim().length > 200 && main.length < body.length * 0.9) {
                const rest = tidy(body.replace(main, ''));
                content = `${tidy(main)}${rest ? `\n\n---\nThe rest of the page:\n\n${rest}` : ''}`;
            }
            return { title: document.title, url: location.href, text: content };
        };

        const view = () => ({ width: innerWidth, height: innerHeight, shot: shotScale() });

        return { tree, find, text, view, byRef, refOf };
    })();
}
