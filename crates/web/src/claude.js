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

        // Acting: the events a mouse and a keyboard would send, from Sail's
        // world. Pages hear them as usual; the browser runs a click's own
        // work (following a link, sending a form, ticking a box) itself.

        const FOCUSABLE = 'a[href], area[href], button, input, select, textarea, summary, iframe, [tabindex], [contenteditable=""], [contenteditable="true"]';
        const TEXT_INPUTS = new Set(['text', 'search', 'email', 'url', 'tel', 'password', 'number', 'date', 'datetime-local', 'month', 'time', 'week']);

        const describe = (element) => {
            const role = roleOf(element) ?? element.localName;
            const name = nameOf(element, role);
            return `${role}${name ? ` ${quoted(name)}` : ''} [${refOf(element)}]`;
        };

        const alive = (ref) => {
            const element = byRef(ref);
            if (!element || !element.isConnected) {
                throw new Error(`${ref} is no longer on the page: read it again with read_page or find.`);
            }
            return element;
        };

        // The element at a point of the screenshot, through open shadow roots.
        const at = (x, y) => {
            const scale = shotScale();
            const cx = x / scale;
            const cy = y / scale;
            if (cx < 0 || cy < 0 || cx > innerWidth || cy > innerHeight) {
                throw new Error(`(${x}, ${y}) is outside the visible part of the page.`);
            }
            let element = document.elementFromPoint(cx, cy);
            while (element?.shadowRoot) {
                const inner = element.shadowRoot.elementFromPoint(cx, cy);
                if (!inner || inner === element) break;
                element = inner;
            }
            if (!element) throw new Error(`There is nothing at (${x}, ${y}).`);
            return { element, cx, cy };
        };

        // What a call acts on, brought into view, and where it is hit.
        const target = ({ ref, x, y }) => {
            if (ref) {
                const element = alive(ref);
                let rect = element.getBoundingClientRect();
                const view = element.ownerDocument.defaultView;
                if (rect.bottom < 0 || rect.top > view.innerHeight || rect.right < 0 || rect.left > view.innerWidth) {
                    element.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
                    rect = element.getBoundingClientRect();
                }
                return { element, cx: rect.left + rect.width / 2, cy: rect.top + rect.height / 2 };
            }
            if (typeof x === 'number' && typeof y === 'number') return at(x, y);
            throw new Error('Say what to act on: a ref, or x and y.');
        };

        const mouse = (element, cx, cy, extra = {}) => ({
            bubbles: true,
            cancelable: true,
            composed: true,
            view: element.ownerDocument.defaultView,
            clientX: cx,
            clientY: cy,
            screenX: cx + screenX,
            screenY: cy + screenY,
            button: extra.button ?? 0,
            buttons: extra.buttons ?? 0,
            detail: extra.detail ?? 0,
        });
        const pointerOf = (init) => ({ ...init, pointerId: 1, pointerType: 'mouse', isPrimary: true });
        const fire = (element, Kind, type, init) => element.dispatchEvent(new Kind(type, init));

        let pointed = null;
        const pointAt = (element, cx, cy) => {
            if (pointed && pointed !== element && pointed.isConnected) {
                const leaving = mouse(pointed, cx, cy);
                fire(pointed, PointerEvent, 'pointerout', pointerOf(leaving));
                fire(pointed, MouseEvent, 'mouseout', leaving);
                fire(pointed, PointerEvent, 'pointerleave', pointerOf({ ...leaving, bubbles: false }));
                fire(pointed, MouseEvent, 'mouseleave', { ...leaving, bubbles: false });
            }
            const init = mouse(element, cx, cy);
            if (pointed !== element) {
                fire(element, PointerEvent, 'pointerover', pointerOf(init));
                fire(element, PointerEvent, 'pointerenter', pointerOf({ ...init, bubbles: false }));
                fire(element, MouseEvent, 'mouseover', init);
                fire(element, MouseEvent, 'mouseenter', { ...init, bubbles: false });
            }
            fire(element, PointerEvent, 'pointermove', pointerOf(init));
            fire(element, MouseEvent, 'mousemove', init);
            pointed = element;
        };

        // Something else under the point where an element is hit.
        const covering = (element, cx, cy) => {
            const hit = element.ownerDocument.elementFromPoint(cx, cy);
            if (!hit || hit === element || element.contains(hit) || hit.contains(element)) return '';
            return ` (on screen ${describe(hit)} covers it)`;
        };

        const click = (call) => {
            const { element, cx, cy } = target(call);
            const button = { left: 0, middle: 1, right: 2 }[call.button ?? 'left'] ?? 0;
            const buttons = [1, 4, 2][button];
            const covered = call.ref ? covering(element, cx, cy) : '';
            pointAt(element, cx, cy);
            const times = call.double ? 2 : 1;
            for (let detail = 1; detail <= times; detail++) {
                const down = mouse(element, cx, cy, { button, buttons, detail });
                const up = mouse(element, cx, cy, { button, detail });
                const pressed = fire(element, PointerEvent, 'pointerdown', pointerOf(down)) && fire(element, MouseEvent, 'mousedown', down);
                // What a press does by itself: the focus moves.
                if (pressed && detail === 1 && button === 0) {
                    const doc = element.ownerDocument;
                    const focusable = element.closest?.(FOCUSABLE);
                    if (focusable && focusable !== doc.activeElement) {
                        focusable.focus({ preventScroll: true });
                    } else if (!focusable && doc.activeElement && doc.activeElement !== doc.body) {
                        doc.activeElement.blur?.();
                    }
                }
                fire(element, PointerEvent, 'pointerup', pointerOf(up));
                fire(element, MouseEvent, 'mouseup', up);
                if (button === 0) fire(element, MouseEvent, 'click', up);
                else if (button === 1) fire(element, MouseEvent, 'auxclick', up);
            }
            if (button === 2) fire(element, MouseEvent, 'contextmenu', mouse(element, cx, cy, { button: 2, detail: 1 }));
            if (call.double && button === 0) fire(element, MouseEvent, 'dblclick', mouse(element, cx, cy, { detail: 2 }));
            const how = call.double ? 'Double-clicked' : button === 2 ? 'Right-clicked' : 'Clicked';
            return `${how} ${describe(element)}${covered}.`;
        };

        const hover = (call) => {
            const { element, cx, cy } = target(call);
            pointAt(element, cx, cy);
            return `Pointing at ${describe(element)}.`;
        };

        const editable = (element) => {
            if (!element) return false;
            if (element.isContentEditable) return true;
            if (element.disabled || element.readOnly) return false;
            if (element.localName === 'textarea') return true;
            return element.localName === 'input' && TEXT_INPUTS.has((element.type || 'text').toLowerCase());
        };

        // The element with the keyboard, inside shadow roots and frames.
        const focused = () => {
            let active = document.activeElement;
            while (active) {
                if (active.shadowRoot?.activeElement) {
                    active = active.shadowRoot.activeElement;
                    continue;
                }
                if (active.localName === 'iframe') {
                    try {
                        const inner = active.contentDocument?.activeElement;
                        if (inner && inner !== active.contentDocument.body) {
                            active = inner;
                            continue;
                        }
                    } catch (_) {
                        // Another site's frame.
                    }
                }
                break;
            }
            return active ?? document.body;
        };

        const setValue = (element, value) => {
            const prototype = element.localName === 'textarea' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, value);
        };

        // Text written where the caret is, as typing writes it.
        const insert = (element, text) => {
            if (element.ownerDocument.execCommand('insertText', false, text)) return;
            // Fields WebKit does not edit by command (numbers, dates): the
            // value, and the event the page waits for.
            if ('value' in element) {
                const start = element.selectionStart ?? element.value.length;
                const end = element.selectionEnd ?? element.value.length;
                setValue(element, element.value.slice(0, start) + text + element.value.slice(end));
                try {
                    element.setSelectionRange(start + text.length, start + text.length);
                } catch (_) {
                    // Fields without a caret.
                }
                element.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data: text }));
            }
        };

        const keyboard = (element, key) => ({
            key: key.key,
            code: key.code ?? '',
            keyCode: key.keyCode ?? 0,
            which: key.keyCode ?? 0,
            metaKey: !!key.meta,
            ctrlKey: !!key.ctrl,
            altKey: !!key.alt,
            shiftKey: !!key.shift,
            bubbles: true,
            cancelable: true,
            composed: true,
            view: element.ownerDocument.defaultView,
        });

        const keyFor = (character) => {
            if (character === '\n') return { key: 'Enter', code: 'Enter', keyCode: 13 };
            const upper = character.toUpperCase();
            if (/^[a-z]$/i.test(character)) return { key: character, code: `Key${upper}`, keyCode: upper.charCodeAt(0), text: character, shift: character !== character.toLowerCase() };
            if (/^[0-9]$/.test(character)) return { key: character, code: `Digit${character}`, keyCode: character.charCodeAt(0), text: character };
            if (character === ' ') return { key: ' ', code: 'Space', keyCode: 32, text: ' ' };
            return { key: character, code: '', keyCode: 0, text: character };
        };

        // Enter: a new line where text has lines, a button pressed, or the
        // field's form sent as the browser sends it (its first submit button).
        const enter = (element) => {
            const doc = element.ownerDocument;
            if (element.isContentEditable) return doc.execCommand('insertParagraph');
            if (element.localName === 'textarea') return insert(element, '\n');
            const type = (element.type ?? '').toLowerCase();
            if (['a', 'button', 'summary'].includes(element.localName) || (element.localName === 'input' && ['submit', 'button', 'reset', 'image'].includes(type))) {
                return element.click();
            }
            const form = element.form ?? null;
            if (form && element.localName === 'input' && !['checkbox', 'radio'].includes(type)) {
                const controls = [...form.elements];
                const submit = controls.find((control) => (control.type === 'submit' || control.type === 'image') && !control.disabled);
                if (submit) return submit.click();
                const fields = controls.filter((control) => control.localName === 'input' && TEXT_INPUTS.has((control.type || 'text').toLowerCase()));
                if (fields.length === 1) return form.requestSubmit ? form.requestSubmit() : form.submit();
            }
        };

        const moveFocus = (element, step) => {
            const all = [...document.querySelectorAll(FOCUSABLE)].filter((candidate) =>
                !candidate.disabled && candidate.tabIndex >= 0 && !(candidate.localName === 'input' && candidate.type === 'hidden')
                && candidate.getClientRects().length && !hidden(candidate));
            const order = [...all.filter((candidate) => candidate.tabIndex > 0).sort((a, b) => a.tabIndex - b.tabIndex),
                ...all.filter((candidate) => candidate.tabIndex === 0)];
            if (!order.length) return;
            const here = order.indexOf(element);
            const next = here < 0 ? order[step > 0 ? 0 : order.length - 1] : order[(here + step + order.length) % order.length];
            next.focus();
            if (editable(next) && typeof next.select === 'function') next.select();
        };

        const caret = (element, key) => {
            const back = ['ArrowLeft', 'ArrowUp', 'Home', 'PageUp'].includes(key.key);
            if (typeof element.selectionStart === 'number') {
                const length = element.value.length;
                const start = element.selectionStart;
                const end = element.selectionEnd;
                let to;
                if (key.key === 'ArrowLeft') to = Math.max(0, (key.shift ? start : Math.min(start, end)) - (start === end || key.shift ? 1 : 0));
                else if (key.key === 'ArrowRight') to = Math.min(length, (key.shift ? end : Math.max(start, end)) + (start === end || key.shift ? 1 : 0));
                else to = back ? 0 : length;
                if (key.shift) element.setSelectionRange(Math.min(start, to), Math.max(end, to));
                else element.setSelectionRange(to, to);
                return;
            }
            const unit = {
                ArrowLeft: 'character', ArrowRight: 'character', ArrowUp: 'line', ArrowDown: 'line',
                Home: 'lineboundary', End: 'lineboundary', PageUp: 'documentboundary', PageDown: 'documentboundary',
            }[key.key];
            element.ownerDocument.getSelection()?.modify(key.shift ? 'extend' : 'move', back ? 'backward' : 'forward', unit);
        };

        const page = () => document.scrollingElement ?? document.documentElement;

        const scrollKey = (key) => {
            const box = page();
            const step = innerHeight * 0.85;
            if (key.key === 'Home') return box.scrollTo({ top: 0, behavior: 'instant' });
            if (key.key === 'End') return box.scrollTo({ top: box.scrollHeight, behavior: 'instant' });
            const [left, top] = {
                ArrowDown: [0, 40], ArrowUp: [0, -40], ArrowLeft: [-40, 0], ArrowRight: [40, 0],
                PageDown: [0, step], PageUp: [0, -step], ' ': [0, key.shift ? -step : step],
            }[key.key] ?? [0, 0];
            box.scrollBy({ left, top, behavior: 'instant' });
        };

        // What a key does by itself when the page lets it.
        const keyDefault = (element, key) => {
            const doc = element.ownerDocument;
            const field = editable(element);
            if (key.meta || key.ctrl) {
                const letter = key.key.toLowerCase();
                if (letter === 'a') {
                    if (field && typeof element.select === 'function') element.select();
                    else doc.execCommand('selectAll');
                } else if (letter === 'z') {
                    doc.execCommand(key.shift ? 'redo' : 'undo');
                }
                return;
            }
            switch (key.key) {
                case 'Enter': return enter(element);
                case 'Tab': return moveFocus(element, key.shift ? -1 : 1);
                case 'Backspace': if (field) doc.execCommand('delete'); return;
                case 'Delete': if (field) doc.execCommand('forwardDelete'); return;
                case 'Escape': return;
                case ' ':
                    if (field) return insert(element, ' ');
                    if (['button', 'summary'].includes(element.localName) || (element.localName === 'input' && ['checkbox', 'radio', 'button', 'submit'].includes(element.type))) {
                        return element.click();
                    }
                    return scrollKey(key);
                case 'ArrowDown': case 'ArrowUp': case 'ArrowLeft': case 'ArrowRight':
                case 'Home': case 'End': case 'PageUp': case 'PageDown':
                    return field ? caret(element, key) : scrollKey(key);
            }
            if (key.text && field) insert(element, key.text);
        };

        const pressOne = (key) => {
            const element = focused();
            const init = keyboard(element, key);
            if (element.dispatchEvent(new KeyboardEvent('keydown', init))) {
                const writes = key.text && !key.meta && !key.ctrl;
                if (writes || key.key === 'Enter') {
                    element.dispatchEvent(new KeyboardEvent('keypress', { ...init, charCode: key.key === 'Enter' ? 13 : key.text.codePointAt(0) }));
                }
                keyDefault(element, key);
            }
            // The key comes up where it went down, even if the focus moved.
            element.dispatchEvent(new KeyboardEvent('keyup', init));
        };

        const press = ({ keys, repeat }) => {
            for (let round = 0; round < Math.max(1, Math.min(50, repeat ?? 1)); round++) {
                for (const key of keys) pressOne(key);
            }
            const now = focused();
            const where = now && now !== document.body && now !== document.documentElement ? describe(now) : 'the page';
            return `Pressed ${keys.map((key) => [key.meta && 'cmd', key.ctrl && 'ctrl', key.alt && 'alt', key.shift && 'shift', key.key === ' ' ? 'Space' : key.key].filter(Boolean).join('+')).join(' ')}. The keyboard is on ${where}.`;
        };

        const type = ({ text, ref }) => {
            let element = focused();
            if (ref) {
                element = target({ ref }).element;
                if (element !== focused()) element.focus({ preventScroll: true });
                if (typeof element.setSelectionRange === 'function' && typeof element.value === 'string') {
                    try {
                        element.setSelectionRange(element.value.length, element.value.length);
                    } catch (_) {
                        // Fields without a caret (numbers, dates).
                    }
                } else if (element.isContentEditable) {
                    const range = element.ownerDocument.createRange();
                    range.selectNodeContents(element);
                    range.collapse(false);
                    const selection = element.ownerDocument.getSelection();
                    selection.removeAllRanges();
                    selection.addRange(range);
                }
            }
            if (!editable(element)) {
                throw new Error(ref
                    ? `${describe(element)} cannot be typed into: give a text field.`
                    : 'No text field has the keyboard: give the ref of the field, or click it first.');
            }
            const characters = [...String(text)];
            for (let index = 0; index < characters.length; index++) {
                // A long text: the first keys one by one, the rest at once.
                if (index >= 300) {
                    insert(element, characters.slice(index).join(''));
                    break;
                }
                const key = keyFor(characters[index]);
                const init = keyboard(element, key);
                if (element.dispatchEvent(new KeyboardEvent('keydown', init))) {
                    element.dispatchEvent(new KeyboardEvent('keypress', { ...init, charCode: key.key === 'Enter' ? 13 : characters[index].codePointAt(0) }));
                    if (key.key === 'Enter') enter(element);
                    else insert(element, characters[index]);
                }
                element.dispatchEvent(new KeyboardEvent('keyup', init));
            }
            const value = element.localName === 'input' && element.type === 'password' ? '' : ` It now reads ${quoted(clean(element.value ?? element.innerText, 120))}.`;
            return `Typed ${characters.length} characters into ${describe(element)}.${value}`;
        };

        // The box that scrolls an element: its own, or the page.
        const scrollable = (element) => {
            for (let node = element; node && node !== document.documentElement && node !== document.body;) {
                if (node.nodeType === 1) {
                    const style = getComputedStyle(node);
                    const vertical = /(auto|scroll|overlay)/.test(style.overflowY) && node.scrollHeight > node.clientHeight + 1;
                    const sideways = /(auto|scroll|overlay)/.test(style.overflowX) && node.scrollWidth > node.clientWidth + 1;
                    if (vertical || sideways) return node;
                }
                node = node.parentElement ?? node.getRootNode?.().host ?? null;
            }
            return page();
        };

        const scroll = ({ direction, amount, ref, x, y }) => {
            if (!direction) {
                if (!ref) throw new Error('Say which way to scroll, or give the ref of what to bring into view.');
                const element = alive(ref);
                element.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
                return `${describe(element)} is in view.`;
            }
            const distance = Math.max(1, Math.min(50, amount ?? 3)) * 100;
            const [left, top] = { up: [0, -distance], down: [0, distance], left: [-distance, 0], right: [distance, 0] }[direction] ?? [0, 0];
            let element = null;
            let cx = innerWidth / 2;
            let cy = innerHeight / 2;
            if (ref || (typeof x === 'number' && typeof y === 'number')) ({ element, cx, cy } = target({ ref, x, y }));
            const box = element ? scrollable(element) : page();
            const wheeled = element ?? document.elementFromPoint(cx, cy) ?? document.body;
            const before = [box.scrollLeft, box.scrollTop];
            const wheel = new WheelEvent('wheel', { ...mouse(wheeled, cx, cy), deltaX: left, deltaY: top, deltaMode: 0 });
            if (wheeled.dispatchEvent(wheel)) box.scrollBy({ left, top, behavior: 'instant' });
            const where = box === page() ? 'The page' : describe(box);
            if (box.scrollLeft === before[0] && box.scrollTop === before[1]) {
                return `${where} did not move: it may be at its end, or scroll on its own.`;
            }
            return `${where} is now at ${Math.round(box.scrollLeft)},${Math.round(box.scrollTop)} of ${box.scrollWidth}×${box.scrollHeight}.`;
        };

        const formInput = ({ ref, value }) => {
            const element = alive(ref);
            const tag = element.localName;
            const type = (element.type ?? '').toLowerCase();
            if (tag === 'input' && (type === 'checkbox' || type === 'radio')) {
                const wanted = value === true || ['true', 'on', 'yes', '1', 'checked'].includes(String(value).trim().toLowerCase());
                if (element.checked !== wanted) {
                    if (type === 'radio' && !wanted) throw new Error('A radio button goes off when another of its group is chosen.');
                    element.click();
                }
                return `${describe(element)} is ${element.checked ? 'checked' : 'unchecked'}.`;
            }
            if (tag === 'input' && type === 'file') throw new Error('Files to upload are the user\'s: Sail does not choose them for you.');
            if (tag === 'select') {
                const wanted = (Array.isArray(value) ? value : [value]).map((one) => String(one).trim().toLowerCase());
                const options = [...element.options];
                const chosen = options.filter((option) => wanted.includes(option.value.trim().toLowerCase()) || wanted.includes(option.text.trim().toLowerCase()));
                if (!chosen.length) {
                    throw new Error(`${describe(element)} has no option ${quoted(String(value))}; it has ${options.slice(0, 40).map((option) => quoted(clean(option.text, 40))).join(', ')}.`);
                }
                element.focus({ preventScroll: true });
                if (element.multiple) for (const option of options) option.selected = chosen.includes(option);
                else element.selectedIndex = chosen[0].index;
                element.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
                element.dispatchEvent(new Event('change', { bubbles: true }));
                return `${describe(element)} is set to ${chosen.map((option) => quoted(clean(option.text, 60))).join(', ')}.`;
            }
            const text = String(value);
            if (element.isContentEditable) {
                element.focus({ preventScroll: true });
                const range = element.ownerDocument.createRange();
                range.selectNodeContents(element);
                const selection = element.ownerDocument.getSelection();
                selection.removeAllRanges();
                selection.addRange(range);
                if (!element.ownerDocument.execCommand('insertText', false, text)) element.textContent = text;
                return `${describe(element)} now reads ${quoted(clean(element.innerText, 120))}.`;
            }
            if (tag === 'input' || tag === 'textarea') {
                if (element.disabled || element.readOnly) throw new Error(`${describe(element)} cannot be changed.`);
                element.focus({ preventScroll: true });
                setValue(element, text);
                element.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText', data: text }));
                element.dispatchEvent(new Event('change', { bubbles: true }));
                return type === 'password' ? `${describe(element)} is filled in.` : `${describe(element)} now reads ${quoted(clean(element.value, 120))}.`;
            }
            throw new Error(`${describe(element)} is not a form field: use click or type.`);
        };

        return { tree, find, text, view, byRef, refOf, click, hover, type, press, scroll, formInput };
    })();
}
