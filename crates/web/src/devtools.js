// Sail's developer tools, in the page's own world while they are open:
// the console's messages and the page's errors, the requests the page made
// (from the browser's resource timing, with the method and status of fetch
// and XMLHttpRequest), sent to Sail in batches.
(() => {
    if (window.__sailDevtools) return;
    Object.defineProperty(window, "__sailDevtools", { value: true, enumerable: false });

    let queue = [];
    let timer = 0;
    const flush = () => {
        timer = 0;
        const batch = queue;
        queue = [];
        try {
            __sailDevtoolsPost("devtools:" + JSON.stringify(batch));
        } catch (error) {}
    };
    const push = (item) => {
        if (queue.length > 2000) return;
        queue.push(item);
        if (!timer) timer = setTimeout(flush, 200);
    };

    // An element of the page (not one of their prototypes).
    const isElement = (value) => {
        try { return typeof Element !== "undefined" && value instanceof Element && value.nodeType === 1; } catch (error) { return false; }
    };
    // A value as the console shows it, a few levels deep.
    const show = (value, depth = 0) => {
        try {
            if (value === undefined) return "undefined";
            if (value === null) return "null";
            const type = typeof value;
            if (type === "string") return depth ? JSON.stringify(value) : value;
            if (type === "number" || type === "boolean" || type === "bigint") return String(value);
            if (type === "symbol") return value.toString();
            if (type === "function") return "ƒ " + (value.name || "anonima") + "()";
            // A prototype, by the name of what it makes.
            if (Object.prototype.hasOwnProperty.call(value, "constructor") && typeof value.constructor === "function"
                && value.constructor.prototype === value) return value.constructor.name || "Object";
            if (value instanceof Error) return value.name + ": " + value.message + (value.stack ? "\n" + value.stack : "");
            if (isElement(value)) {
                const classes = typeof value.className === "string" && value.className.trim()
                    ? "." + value.className.trim().split(/\s+/).join(".") : "";
                return "<" + value.tagName.toLowerCase() + (value.id ? "#" + value.id : "") + classes + ">";
            }
            if (value instanceof Promise) return "Promise";
            if (value instanceof Map) return "Map(" + value.size + ")";
            if (value instanceof Set) return "Set(" + value.size + ")";
            // Lists of the page (children, querySelectorAll…), by their length.
            if (!Array.isArray(value) && typeof value.length === "number" && typeof value[Symbol.iterator] === "function") {
                return (value.constructor?.name || "Lista") + "(" + value.length + ")";
            }
            if (depth > 2) return Array.isArray(value) ? "[…]" : "{…}";
            if (Array.isArray(value)) {
                return "[" + value.slice(0, 50).map((item) => show(item, depth + 1)).join(", ")
                    + (value.length > 50 ? ", …" : "") + "]";
            }
            const keys = Object.keys(value);
            const name = value.constructor?.name && value.constructor.name !== "Object" ? value.constructor.name + " " : "";
            return name + "{" + keys.slice(0, 30).map((key) => key + ": " + show(value[key], depth + 1)).join(", ")
                + (keys.length > 30 ? ", …" : "") + "}";
        } catch (error) {
            return String(value);
        }
    };
    Object.defineProperty(window, "__sailShow", { value: show, enumerable: false });

    // Where a call came from: the first page script on the stack, past
    // `skip` frames of the tools' own (which carry the page's address too).
    const caller = (skip = 2) => {
        const lines = (new Error().stack || "").split("\n").slice(skip);
        for (const line of lines) {
            const found = line.match(/(https?:\/\/[^\s)]+)/);
            if (found) return found[1];
        }
        return "";
    };

    // The listeners the page adds, by target, for the elements' listeners
    // and getEventListeners(): those added since the tools opened (a page
    // loaded with them open shows them all).
    const listenersOf = new WeakMap();
    let listenerCount = 0;
    const nativeAdd = EventTarget.prototype.addEventListener;
    const nativeRemove = EventTarget.prototype.removeEventListener;
    // The tools' own listeners, kept out of the page's.
    const listen = (target, ...args) => nativeAdd.apply(target, args);
    const unlisten = (target, ...args) => nativeRemove.apply(target, args);
    const captureOf = (options) => typeof options === "boolean" ? options : !!options?.capture;
    EventTarget.prototype.addEventListener = function (type, listener, options) {
        try {
            // The tools' own listeners do not come through here.
            if (listener) {
                const src = caller();
                const list = listenersOf.get(this) || [];
                const capture = captureOf(options);
                if (!list.some((entry) => entry.type === type && entry.listener === listener && entry.capture === capture)) {
                    list.push({ type: String(type), listener, capture, once: !!options?.once, passive: !!options?.passive, src });
                    listenersOf.set(this, list);
                    listenerCount += 1;
                }
            }
        } catch (error) {}
        return nativeAdd.apply(this, arguments);
    };
    EventTarget.prototype.removeEventListener = function (type, listener, options) {
        try {
            const list = listenersOf.get(this);
            const capture = captureOf(options);
            const index = list ? list.findIndex((entry) => entry.type === type && entry.listener === listener && entry.capture === capture) : -1;
            if (index >= 0) { list.splice(index, 1); listenerCount -= 1; }
        } catch (error) {}
        return nativeRemove.apply(this, arguments);
    };

    push({ k: "page", url: location.href, origin: performance.timeOrigin });

    // The page's vitals, watched from its start: the largest paint and how
    // much the layout shifted.
    const vitals = { lcp: null, lcpElement: "", cls: 0, inp: 0 };
    try {
        new PerformanceObserver((list) => {
            for (const entry of list.getEntries()) {
                vitals.lcp = entry.renderTime || entry.loadTime || entry.startTime;
                vitals.lcpElement = entry.element ? entry.element.tagName.toLowerCase() : "";
            }
        }).observe({ type: "largest-contentful-paint", buffered: true });
    } catch (error) {}
    try {
        new PerformanceObserver((list) => {
            for (const entry of list.getEntries()) if (!entry.hadRecentInput) vitals.cls += entry.value;
        }).observe({ type: "layout-shift", buffered: true });
    } catch (error) {}
    try {
        new PerformanceObserver((list) => {
            for (const entry of list.getEntries()) vitals.inp = Math.max(vitals.inp, entry.duration);
        }).observe({ type: "event", buffered: true, durationThreshold: 16 });
    } catch (error) {}
    // The page's tree is whole: the elements can be read.
    if (document.readyState === "loading") {
        listen(window, "DOMContentLoaded", () => push({ k: "ready" }));
    } else {
        push({ k: "ready" });
    }

    const hidden = (name, value) => Object.defineProperty(window, name, { value, enumerable: false, configurable: true });

    // Objects the tools can open, kept by number (the oldest let go past
    // 3000), and how a value is told: a primitive as text, an object with
    // its number, an element with its place in the tree too.
    const objects = new Map();
    let nextObject = 1;
    const keep = (value) => {
        const id = nextObject++;
        objects.set(id, value);
        if (objects.size > 3000) objects.delete(objects.keys().next().value);
        return id;
    };
    const describe = (value) => {
        const type = typeof value;
        if (value === null || (type !== "object" && type !== "function")) {
            return { t: value === null ? "null" : type, v: show(value, 1) };
        }
        const described = { t: type === "function" ? "function" : Array.isArray(value) ? "array" : "object", v: show(value, 1), id: keep(value) };
        try {
            if (isElement(value)) {
                described.t = "element";
                const path = pathOf(value);
                if (path) described.path = path;
            }
        } catch (error) {}
        return described;
    };
    hidden("__sailDescribe", (value) => {
        try { Object.defineProperty(window, "$_", { value, configurable: true, writable: true, enumerable: false }); } catch (error) {}
        return JSON.stringify(describe(value));
    });
    hidden("__sailProps", (id) => {
        const value = objects.get(id);
        if (value === undefined) return "[]";
        const props = [];
        const add = (key, get) => {
            try { props.push({ k: String(key), ...describe(get()) }); }
            catch (error) { props.push({ k: String(key), t: "error", v: "(" + error.name + ")" }); }
        };
        try {
            if (value instanceof Map) {
                let index = 0;
                for (const [key, entry] of value) { if (index++ >= 300) break; add(show(key, 1) + " →", () => entry); }
                add("size", () => value.size);
            } else if (value instanceof Set) {
                let index = 0;
                for (const entry of value) { if (index >= 300) break; add(index++, () => entry); }
                add("size", () => value.size);
            } else {
                const names = Object.getOwnPropertyNames(value).slice(0, 400);
                for (const name of names) add(name, () => value[name]);
                if (isElement(value)) {
                    for (const name of ["tagName", "id", "className", "textContent", "children", "parentElement", "style", "dataset"]) {
                        add(name, () => value[name]);
                    }
                }
            }
            const prototype = Object.getPrototypeOf(value);
            if (prototype) props.push({ k: "[[Prototype]]", ...describe(prototype) });
        } catch (error) {}
        return JSON.stringify(props);
    });

    // console.log's %s %d %i %f %o %O %c, as browsers apply them.
    const format = (args) => {
        if (typeof args[0] !== "string" || !args[0].includes("%")) return args;
        const rest = args.slice(1);
        const head = args[0].replace(/%([sdifoOc%])/g, (all, kind) => {
            if (kind === "%") return "%";
            if (!rest.length) return all;
            const value = rest.shift();
            if (kind === "c") return "";
            if (kind === "d" || kind === "i") return String(parseInt(value, 10));
            if (kind === "f") return String(parseFloat(value));
            if (kind === "s") return String(value);
            return show(value, 1);
        });
        return [head, ...rest];
    };
    let depth = 0;
    // While code typed in the console runs, its messages come from it, not
    // from a file of the page.
    let fromConsole = false;
    const tell = (level, args, extra) => {
        const shown = format(args);
        // caller, tell, the wrapper's listener, the wrapper: then the page.
        push({ k: "console", level, depth, text: shown.map((arg) => show(arg)).join(" ").slice(0, 20000),
               args: shown.slice(0, 20).map(describe), src: fromConsole ? "" : caller(4), ...extra });
    };
    const wrap = (name, run) => {
        const original = console[name];
        if (!original) return;
        console[name] = function (...args) {
            try { run(args); } catch (error) {}
            return original.apply(this, args);
        };
    };
    for (const level of ["log", "info", "warn", "error", "debug"]) wrap(level, (args) => tell(level, args));
    wrap("dir", (args) => tell("log", args.slice(0, 1)));
    wrap("group", (args) => { tell("log", args.length ? args : ["console.group"], { group: true }); depth += 1; });
    wrap("groupCollapsed", (args) => { tell("log", args.length ? args : ["console.group"], { group: true, collapsed: true }); depth += 1; });
    wrap("groupEnd", () => { depth = Math.max(0, depth - 1); });
    const timers = new Map();
    const counts = new Map();
    wrap("time", (args) => timers.set(String(args[0] ?? "default"), performance.now()));
    const elapsed = (label) => {
        const started = timers.get(label);
        return started === undefined ? label + ": timer inesistente" : label + ": " + (performance.now() - started).toFixed(3) + " ms";
    };
    wrap("timeLog", (args) => tell("info", [elapsed(String(args[0] ?? "default")), ...args.slice(1)]));
    wrap("timeEnd", (args) => { const label = String(args[0] ?? "default"); tell("info", [elapsed(label)]); timers.delete(label); });
    wrap("count", (args) => {
        const label = String(args[0] ?? "default");
        counts.set(label, (counts.get(label) || 0) + 1);
        tell("info", [label + ": " + counts.get(label)]);
    });
    wrap("countReset", (args) => counts.delete(String(args[0] ?? "default")));
    wrap("assert", (args) => { if (!args[0]) tell("error", ["Asserzione fallita:", ...args.slice(1)]); });
    wrap("trace", (args) => {
        const stack = (new Error().stack || "").split("\n").slice(2).join("\n");
        tell("log", [...(args.length ? args : ["console.trace"]), "\n" + stack]);
    });
    wrap("table", (args) => {
        const data = args[0];
        if (!data || typeof data !== "object") { tell("log", args); return; }
        const rows = Array.isArray(data) ? data.map((row, index) => [index, row]) : Object.entries(data);
        const columns = [];
        for (const [, row] of rows.slice(0, 200)) {
            if (row && typeof row === "object") for (const key of Object.keys(row)) if (!columns.includes(key) && columns.length < 20) columns.push(key);
        }
        const plain = !columns.length;
        const table = {
            cols: ["(indice)", ...(plain ? ["Valore"] : columns)],
            rows: rows.slice(0, 200).map(([key, row]) => [String(key), ...(plain ? [show(row, 1)] : columns.map((column) =>
                row && typeof row === "object" && column in row ? show(row[column], 1) : ""))]),
        };
        tell("log", ["console.table (" + rows.length + " righe)"], { table });
    });
    wrap("clear", () => push({ k: "console-clear" }));

    // The console's own words, as in Chrome and Safari: set only where the
    // page has none of its own, and given back to the page as soon as it
    // sets the name itself.
    const EVENTS = {
        mouse: ["mousedown", "mouseup", "click", "dblclick", "mousemove", "mouseover", "mouseout", "wheel"],
        key: ["keydown", "keyup", "keypress", "input"],
        touch: ["touchstart", "touchmove", "touchend", "touchcancel"],
        pointer: ["pointerdown", "pointerup", "pointermove", "pointerover", "pointerout", "pointercancel"],
        control: ["resize", "scroll", "focus", "blur", "select", "change", "submit", "reset"],
    };
    const monitored = new WeakMap();
    const eventTypes = (types) => {
        const names = types == null ? Object.keys(EVENTS) : Array.isArray(types) ? types : [types];
        return names.flatMap((name) => EVENTS[name] || [name]);
    };
    const helpers = {
        $: (selector, node = document) => node.querySelector(selector),
        $$: (selector, node = document) => [...node.querySelectorAll(selector)],
        $x: (path, node = document) => {
            const found = document.evaluate(path, node, null, XPathResult.ANY_TYPE, null);
            if (found.resultType === XPathResult.NUMBER_TYPE) return found.numberValue;
            if (found.resultType === XPathResult.STRING_TYPE) return found.stringValue;
            if (found.resultType === XPathResult.BOOLEAN_TYPE) return found.booleanValue;
            const nodes = [];
            for (let next = found.iterateNext(); next; next = found.iterateNext()) nodes.push(next);
            return nodes;
        },
        copy: (value) => {
            let text;
            if (typeof value === "string") text = value;
            else if (typeof Element !== "undefined" && value instanceof Element) text = value.outerHTML;
            else { try { text = JSON.stringify(value, null, 2); } catch (error) { text = String(value); } }
            push({ k: "copy", text: String(text ?? "undefined") });
        },
        keys: (object) => Object.keys(object),
        values: (object) => Object.values(object),
        inspect: (node) => {
            const element = node instanceof Element ? node : node?.parentElement;
            if (element) push({ k: "pick", path: pathOf(element) });
            return node;
        },
        clear: () => push({ k: "console-clear" }),
        dir: (value) => console.dir(value),
        table: (data) => console.table(data),
        monitorEvents: (target, types) => {
            if (!target?.addEventListener) return;
            const listeners = monitored.get(target) || new Map();
            monitored.set(target, listeners);
            for (const type of eventTypes(types)) {
                if (listeners.has(type)) continue;
                const listener = (event) => console.log(event.type, event);
                listeners.set(type, listener);
                listen(target, type, listener, true);
            }
        },
        unmonitorEvents: (target, types) => {
            const listeners = monitored.get(target);
            if (!listeners) return;
            for (const type of eventTypes(types)) {
                const listener = listeners.get(type);
                if (listener) { unlisten(target, type, listener, true); listeners.delete(type); }
            }
        },
        getEventListeners: (target) => {
            const found = {};
            for (const entry of (listenersOf.get(target) || [])) (found[entry.type] ||= []).push({ listener: entry.listener, useCapture: entry.capture, once: entry.once, passive: entry.passive });
            return found;
        },
    };
    hidden("__sailConsoleDone", () => {
        fromConsole = false;
        if (timer) { clearTimeout(timer); flush(); }
        return "";
    });
    hidden("__sailConsoleApi", () => {
        consoleRunAt = performance.now();
        fromConsole = true;
        for (const [name, value] of Object.entries(helpers)) {
            if (name in window) continue;
            Object.defineProperty(window, name, {
                configurable: true,
                enumerable: false,
                get: () => value,
                set: (own) => Object.defineProperty(window, name, { value: own, writable: true, configurable: true, enumerable: true }),
            });
        }
        return "";
    });
    // The console tries what was typed as a value first: when it was
    // statements, the page hears of a syntax error that is not one.
    let consoleRunAt = -1e9;
    listen(window, "error", (event) => {
        const tried = /^SyntaxError/.test(event.message || "") && performance.now() - consoleRunAt < 1500;
        if (event.message && !tried) {
            push({ k: "console", level: "error", text: event.message,
                   src: (event.filename || "") + (event.lineno ? ":" + event.lineno : "") });
        }
    }, true);
    listen(window, "unhandledrejection", (event) => {
        push({ k: "console", level: "error", text: "Promise rifiutata: " + show(event.reason), src: "" });
    });

    // The requests, from the resource timing the browser keeps.
    const entry = (timing) => ({
        k: "net",
        url: timing.name,
        type: timing.entryType === "navigation" ? "document" : (timing.initiatorType || "other"),
        start: timing.startTime,
        dur: timing.duration,
        size: timing.transferSize || 0,
        body: timing.decodedBodySize || 0,
        status: timing.responseStatus || 0,
        proto: timing.nextHopProtocol || "",
        // Queue, DNS, connection, TLS, waiting, download: only where the
        // site allows the details (its own, or Timing-Allow-Origin).
        phases: timing.requestStart > 0 ? [
            Math.max(0, (timing.domainLookupStart || timing.fetchStart) - timing.startTime),
            Math.max(0, timing.domainLookupEnd - timing.domainLookupStart),
            Math.max(0, (timing.secureConnectionStart > 0 ? timing.secureConnectionStart : timing.connectEnd) - timing.connectStart),
            timing.secureConnectionStart > 0 ? Math.max(0, timing.connectEnd - timing.secureConnectionStart) : 0,
            Math.max(0, timing.responseStart - timing.requestStart),
            Math.max(0, timing.responseEnd - timing.responseStart),
        ] : null,
    });
    try {
        performance.setResourceTimingBufferSize(5000);
        new PerformanceObserver((list) => list.getEntries().forEach((timing) => push(entry(timing))))
            .observe({ type: "resource", buffered: true });
    } catch (error) {}
    const page = () => {
        const navigation = performance.getEntriesByType("navigation")[0];
        if (navigation) {
            push(entry(navigation));
            push({ k: "navtiming", dcl: navigation.domContentLoadedEventEnd, load: navigation.loadEventEnd });
        }
    };
    if (document.readyState === "complete") page();
    else listen(window, "load", () => setTimeout(page, 0));

    // What scripts ask for: the method, the headers they set, the body they
    // send, and what comes back (its headers, and its text up to 1 MB).
    const MOST_BODY = 1 << 20;
    const bodyText = (body) => {
        try {
            if (body == null) return null;
            if (typeof body === "string") return body.slice(0, MOST_BODY);
            if (body instanceof URLSearchParams) return body.toString();
            if (typeof FormData !== "undefined" && body instanceof FormData) {
                return [...body.entries()].map(([key, value]) =>
                    key + "=" + (typeof value === "string" ? value : "[file " + (value.name || "") + ", " + value.size + " byte]")).join("\n");
            }
            if (body instanceof Blob) return "[Blob " + (body.type || "") + ", " + body.size + " byte]";
            if (body instanceof ArrayBuffer || ArrayBuffer.isView(body)) return "[binario, " + body.byteLength + " byte]";
            return String(body).slice(0, MOST_BODY);
        } catch (error) { return null; }
    };
    const readable = (type) => !type || /json|text|xml|javascript|ecmascript|html|css|csv|x-www-form-urlencoded|graphql/i.test(type);
    const headerPairs = (headers) => {
        try {
            if (!headers) return [];
            if (headers instanceof Headers) return [...headers.entries()];
            if (Array.isArray(headers)) return headers.map(([key, value]) => [String(key), String(value)]);
            return Object.entries(headers).map(([key, value]) => [key, String(value)]);
        } catch (error) { return []; }
    };
    const nativeFetch = window.fetch;
    if (nativeFetch) {
        window.fetch = function (input, init) {
            const isRequest = typeof Request !== "undefined" && input instanceof Request;
            const url = String(isRequest ? input.url : input);
            const method = String(init?.method || (isRequest ? input.method : "GET")).toUpperCase();
            const sent = headerPairs(init?.headers || (isRequest ? input.headers : null));
            const payload = bodyText(init?.body);
            const started = performance.now();
            return nativeFetch.apply(this, arguments).then(
                (response) => {
                    const type = response.headers.get("content-type") || "";
                    const record = { k: "req", via: "fetch", url: response.url || url, method, status: response.status,
                                     statusText: response.statusText, ctype: type, reqHeaders: sent, payload,
                                     resHeaders: [...response.headers.entries()], start: started, dur: performance.now() - started };
                    if (readable(type) && response.type !== "opaque") {
                        response.clone().text().then(
                            (text) => push({ ...record, body: text.slice(0, MOST_BODY), cut: text.length > MOST_BODY }),
                            () => push(record));
                    } else {
                        push(record);
                    }
                    return response;
                },
                (error) => {
                    push({ k: "req", via: "fetch", url, method, status: 0, reqHeaders: sent, payload, error: String(error) });
                    throw error;
                },
            );
        };
    }
    const open = XMLHttpRequest.prototype.open;
    const send = XMLHttpRequest.prototype.send;
    const setHeader = XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.open = function (method, url) {
        this.__sail = { method: String(method).toUpperCase(), url: String(url), headers: [] };
        return open.apply(this, arguments);
    };
    XMLHttpRequest.prototype.setRequestHeader = function (name, value) {
        this.__sail?.headers.push([String(name), String(value)]);
        return setHeader.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function (body) {
        const request = this;
        const payload = bodyText(body);
        const started = performance.now();
        listen(request, "loadend", () => {
            const info = request.__sail;
            if (!info) return;
            let url = request.responseURL;
            try { url = url || new URL(info.url, location.href).href; } catch (error) {}
            const type = request.getResponseHeader("content-type") || "";
            const resHeaders = (request.getAllResponseHeaders() || "").trim().split(/[\r\n]+/).filter(Boolean)
                .map((line) => { const at = line.indexOf(":"); return [line.slice(0, at).trim(), line.slice(at + 1).trim()]; });
            let text = null;
            try {
                if (request.responseType === "" || request.responseType === "text") text = request.responseText;
                else if (request.responseType === "json") text = JSON.stringify(request.response);
            } catch (error) {}
            push({ k: "req", via: "xhr", url, method: info.method, status: request.status, statusText: request.statusText,
                   ctype: type, reqHeaders: info.headers, payload, resHeaders,
                   body: text != null && readable(type) ? text.slice(0, MOST_BODY) : undefined,
                   cut: text != null && text.length > MOST_BODY, start: started, dur: performance.now() - started,
                   error: request.status === 0 ? "non riuscita" : undefined });
        });
        return send.apply(this, arguments);
    };

    // WebSockets opened from now on: their messages, both ways.
    const NativeSocket = window.WebSocket;
    if (NativeSocket) {
        let sockets = 0;
        const preview = (data) => typeof data === "string" ? data.slice(0, 20000)
            : "[binario, " + (data.byteLength ?? data.size ?? 0) + " byte]";
        const Socket = function (url, protocols) {
            const socket = protocols === undefined ? new NativeSocket(url) : new NativeSocket(url, protocols);
            const id = ++sockets;
            push({ k: "ws", id, ev: "new", url: socket.url });
            listen(socket, "open", () => push({ k: "ws", id, ev: "open", protocol: socket.protocol }));
            listen(socket, "message", (event) => push({ k: "ws", id, ev: "in", data: preview(event.data) }));
            listen(socket, "close", (event) => push({ k: "ws", id, ev: "close", code: event.code, reason: event.reason }));
            listen(socket, "error", () => push({ k: "ws", id, ev: "error" }));
            const sendData = socket.send;
            socket.send = function (data) {
                push({ k: "ws", id, ev: "out", data: preview(data) });
                return sendData.call(this, data);
            };
            return socket;
        };
        Socket.prototype = NativeSocket.prototype;
        Object.assign(Socket, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
        window.WebSocket = Socket;
    }

    // A file of the page, read again from the browser's cache, for the
    // network's response: text, or pictures as base64.
    Object.defineProperty(window, "__sailFetchBody", { enumerable: false, value: (url) => {
        nativeFetch.call(window, url, { cache: "force-cache", credentials: "include" }).then(async (response) => {
            const type = response.headers.get("content-type") || "";
            if (/^image\//i.test(type)) {
                const bytes = new Uint8Array(await response.arrayBuffer());
                if (bytes.length > 8 * MOST_BODY) { push({ k: "body", url, mime: type, error: "immagine troppo grande" }); return; }
                let binary = "";
                for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode.apply(null, bytes.subarray(at, at + 0x8000));
                push({ k: "body", url, mime: type, b64: btoa(binary) });
            } else {
                const text = await response.text();
                push({ k: "body", url, mime: type, text: text.slice(0, 2 * MOST_BODY) });
            }
        }).catch((error) => push({ k: "body", url, error: String(error) }));
        return "";
    } });

    // The elements: the tree, given a level at a time by path (the child
    // indices from <html>; a shadow root comes first among its host's, a
    // frame's page is its frame's one child), the boxes over the one under
    // the pointer, the picker, and what one element is.
    const shadows = new WeakMap();
    const nativeAttach = Element.prototype.attachShadow;
    if (nativeAttach) {
        // Closed shadow roots too, from when the tools are open.
        Element.prototype.attachShadow = function () {
            const root = nativeAttach.apply(this, arguments);
            try { shadows.set(this, root); } catch (error) {}
            return root;
        };
    }
    const shadowOf = (node) => node.nodeType === 1 ? (node.shadowRoot || shadows.get(node) || null) : null;
    const ours = (node) => node.nodeType === 1 && node.hasAttribute("data-sail-devtools");
    const inOurs = (node) => {
        const element = node.nodeType === 1 ? node : node.parentElement;
        return !!element?.closest?.("[data-sail-devtools]");
    };
    const frameDocument = (node) => {
        if (node.nodeType !== 1 || (node.tagName !== "IFRAME" && node.tagName !== "FRAME")) return null;
        try { return node.contentDocument?.documentElement || null; } catch (error) { return null; }
    };
    const kids = (node) => {
        const inner = frameDocument(node);
        if (inner) return [inner];
        const list = [...node.childNodes].filter((child) =>
            (child.nodeType === 1 && !ours(child))
            || child.nodeType === 8
            || (child.nodeType === 3 && child.textContent.trim()));
        const shadow = shadowOf(node);
        return shadow ? [shadow, ...list] : list;
    };
    const at = (path) => {
        let node = document.documentElement;
        for (const index of path || []) {
            node = node && kids(node)[index];
        }
        return node || null;
    };
    const parentOf = (node) => {
        if (node.nodeType === 11) return node.host || null;
        const parent = node.parentNode;
        if (parent && parent.nodeType === 9) return parent.defaultView?.frameElement || null;
        return parent;
    };
    const pathOf = (node) => {
        const path = [];
        while (node && node !== document.documentElement) {
            const parent = parentOf(node);
            if (!parent) return null;
            const index = kids(parent).indexOf(node);
            if (index < 0) return null;
            path.unshift(index);
            node = parent;
        }
        return node ? path : null;
    };
    const viewOf = (node) => node.ownerDocument?.defaultView || window;
    const attributesOf = (node) => [...node.attributes].filter((attr) => !attr.name.startsWith("data-sail-"));
    const summary = (node, index) => {
        if (node.nodeType === 3) return { i: index, t: "text", text: node.textContent.trim().replace(/\s+/g, " ").slice(0, 200) };
        if (node.nodeType === 8) return { i: index, t: "comment", text: node.textContent.trim().slice(0, 120) };
        if (node.nodeType === 11) return { i: index, t: "shadow", text: node.mode || "open", n: kids(node).length };
        const children = kids(node);
        const only = children.length === 1 && children[0].nodeType === 3 ? children[0].textContent.trim().replace(/\s+/g, " ").slice(0, 80) : null;
        let lay = "";
        try {
            const display = viewOf(node).getComputedStyle(node).display;
            lay = display.includes("grid") ? "grid" : display.includes("flex") ? "flex" : "";
        } catch (error) {}
        return {
            i: index, t: "el", tag: node.tagName.toLowerCase(),
            attrs: attributesOf(node).slice(0, 8).map((attr) => [attr.name, attr.value.slice(0, 120)]),
            n: children.length, inline: only, lay, hid: node.hasAttribute("data-sail-hidden"),
        };
    };
    const selectorOf = (node) => {
        const parts = [];
        while (node && node.nodeType === 1 && parts.length < 6) {
            if (node.id) { parts.unshift("#" + CSS.escape(node.id)); break; }
            let part = node.tagName.toLowerCase();
            const parent = node.parentElement;
            if (parent) {
                const same = [...parent.children].filter((child) => child.tagName === node.tagName);
                if (same.length > 1) part += ":nth-of-type(" + (same.indexOf(node) + 1) + ")";
            }
            parts.unshift(part);
            node = parent;
        }
        return parts.join(" > ");
    };
    const labelOf = (node) => {
        if (!node || node.nodeType !== 1) return node?.nodeType === 9 ? "document" : "window";
        const classes = typeof node.className === "string" && node.className.trim()
            ? "." + node.className.trim().split(/\s+/).slice(0, 2).join(".") : "";
        return node.tagName.toLowerCase() + (node.id ? "#" + node.id : "") + classes;
    };
    // Where a frame's page sits in the top page.
    const frameOffset = (node) => {
        let x = 0, y = 0;
        let view = node.ownerDocument?.defaultView;
        while (view && view !== window) {
            const frame = view.frameElement;
            if (!frame) break;
            const rect = frame.getBoundingClientRect();
            x += rect.left + frame.clientLeft;
            y += rect.top + frame.clientTop;
            view = view.parent;
        }
        return { x, y };
    };

    // The boxes over an element, as Chrome draws them: margin, border,
    // padding and content, each in its color, and the element's name.
    let box = null;
    const layers = {};
    let tag = null;
    // The element lit now, if any.
    let marked = null;
    const mark = (node) => {
        if (!node || node.nodeType !== 1) { marked = null; box?.remove(); return; }
        marked = node;
        if (!box) {
            box = document.createElement("div");
            box.setAttribute("data-sail-devtools", "");
            Object.assign(box.style, { position: "fixed", inset: "0", zIndex: "2147483647", pointerEvents: "none" });
            const colors = { margin: "rgba(246, 178, 107, 0.55)", border: "rgba(255, 229, 153, 0.6)", padding: "rgba(147, 196, 125, 0.5)" };
            for (const name of ["margin", "border", "padding", "content"]) {
                const layer = document.createElement("div");
                Object.assign(layer.style, { position: "fixed", boxSizing: "border-box", borderStyle: "solid", borderColor: colors[name] || "transparent" });
                if (name === "content") layer.style.background = "rgba(111, 168, 220, 0.5)";
                layers[name] = layer;
                box.appendChild(layer);
            }
            tag = document.createElement("div");
            Object.assign(tag.style, {
                position: "fixed", padding: "3px 7px", borderRadius: "6px",
                font: "11px/1.3 -apple-system, sans-serif", whiteSpace: "nowrap",
                background: "#0b1426", color: "#dfe6f5", boxShadow: "0 2px 8px rgba(0,0,0,0.35)",
            });
            box.appendChild(tag);
        }
        const style = viewOf(node).getComputedStyle(node);
        const offset = frameOffset(node);
        const rect = node.getBoundingClientRect();
        const sides = (prefix, suffix = "") => ["top", "right", "bottom", "left"].map((side) => parseFloat(style.getPropertyValue(prefix + side + suffix)) || 0);
        const margin = sides("margin-"), border = sides("border-", "-width"), padding = sides("padding-");
        const x = rect.left + offset.x, y = rect.top + offset.y;
        const place = (layer, left, top, width, height, ring) => Object.assign(layer.style, {
            left: left + "px", top: top + "px", width: Math.max(0, width) + "px", height: Math.max(0, height) + "px",
            borderWidth: ring ? ring.map((width) => Math.max(0, width) + "px").join(" ") : "0",
        });
        place(layers.margin, x - Math.max(0, margin[3]), y - Math.max(0, margin[0]),
            rect.width + Math.max(0, margin[1]) + Math.max(0, margin[3]), rect.height + Math.max(0, margin[0]) + Math.max(0, margin[2]), margin);
        place(layers.border, x, y, rect.width, rect.height, border);
        place(layers.padding, x + border[3], y + border[0], rect.width - border[1] - border[3], rect.height - border[0] - border[2], padding);
        place(layers.content, x + border[3] + padding[3], y + border[0] + padding[0],
            rect.width - border[1] - border[3] - padding[1] - padding[3], rect.height - border[0] - border[2] - padding[0] - padding[2], null);
        let name = labelOf(node);
        if (name.length > 48) name = name.slice(0, 47) + "…";
        tag.textContent = name + "  " + Math.round(rect.width * 100) / 100 + " × " + Math.round(rect.height * 100) / 100;
        const above = y - Math.max(0, margin[0]) > 30;
        Object.assign(tag.style, {
            left: Math.max(4, Math.min(x, innerWidth - 260)) + "px",
            top: (above ? y - Math.max(0, margin[0]) - 26 : Math.min(innerHeight - 26, y + rect.height + Math.max(0, margin[2]) + 4)) + "px",
        });
        if (!box.isConnected) document.documentElement.appendChild(box);
    };

    let picking = false;
    // The element itself, inside shadow roots too.
    const targetOf = (event) => {
        const first = event.composedPath ? event.composedPath()[0] : event.target;
        return first && first.nodeType === 1 ? first : event.target;
    };
    const over = (event) => mark(targetOf(event));
    const chosen = (event) => {
        event.preventDefault();
        event.stopPropagation();
        stop();
        push({ k: "pick", path: pathOf(targetOf(event)) });
    };
    const escape = (event) => { if (event.key === "Escape") { stop(); push({ k: "pick", path: null }); } };
    const stop = () => {
        picking = false;
        unlisten(window, "mouseover", over, true);
        unlisten(window, "click", chosen, true);
        unlisten(window, "keydown", escape, true);
        mark(null);
    };

    hidden("__sailDomChosen", (path) => {
        try { Object.defineProperty(window, "$0", { value: at(path), configurable: true, writable: true, enumerable: false }); } catch (error) {}
        return "";
    });
    hidden("__sailDomPathAt", (x, y) => {
        let node = document.elementFromPoint(x, y);
        // Down through shadow roots, to the element itself.
        for (let depth = 0; node && depth < 20; depth++) {
            const inner = shadowOf(node)?.elementFromPoint?.(x, y);
            if (!inner || inner === node) break;
            node = inner;
        }
        return JSON.stringify(node ? pathOf(node) : null);
    });
    hidden("__sailDomRoot", () => JSON.stringify(summary(document.documentElement, 0)));
    hidden("__sailDomChildren", (path) => {
        const node = at(path);
        return JSON.stringify(node ? kids(node).slice(0, 1000).map(summary) : []);
    });
    hidden("__sailDomMark", (path) => { mark(path ? at(path) : null); return ""; });
    hidden("__sailDomPick", (on) => {
        if (on && !picking) {
            picking = true;
            listen(window, "mouseover", over, true);
            listen(window, "click", chosen, true);
            listen(window, "keydown", escape, true);
        } else if (!on) {
            stop();
        }
        return "";
    });
    hidden("__sailDomShow", (path) => {
        const node = at(path);
        if (node && node.nodeType === 1) {
            node.scrollIntoView({ block: "center", behavior: "smooth" });
            // Lit a moment, to be found, then the page as it is.
            setTimeout(() => {
                mark(node);
                setTimeout(() => { if (marked === node) mark(null); }, 1500);
            }, 350);
        }
        return "";
    });
    hidden("__sailDomDescribe", (path) => {
        const node = at(path);
        return node ? JSON.stringify(describe(node)) : "";
    });

    // CSS: the rules that reach an element, in the cascade's order, with
    // what each one gives and what is overridden. Style sheets of other
    // sites cannot be read by the page: Sail reads them and hands them in,
    // parsed apart (not applied) to be read like the others.
    const parsedSheets = new Map();
    let ruleRefs = [];
    const disabled = new WeakMap();
    const rulesOf = (sheet) => {
        try { return sheet.cssRules; } catch (error) {
            const copy = sheet.href && parsedSheets.get(sheet.href);
            return copy ? copy.cssRules : null;
        }
    };
    const readOnly = (sheet) => { try { sheet.cssRules; return false; } catch (error) { return true; } };
    // A list at its top level (commas outside brackets and strings).
    const splitList = (text, separator = ",") => {
        const parts = [];
        let depth = 0, quote = "", start = 0;
        for (let i = 0; i < text.length; i++) {
            const ch = text[i];
            if (quote) { if (ch === "\\") i++; else if (ch === quote) quote = ""; continue; }
            if (ch === "\"" || ch === "'") quote = ch;
            else if (ch === "(" || ch === "[") depth++;
            else if (ch === ")" || ch === "]") depth--;
            else if (ch === separator && depth === 0) { parts.push(text.slice(start, i)); start = i + 1; }
        }
        parts.push(text.slice(start));
        return parts.map((part) => part.trim()).filter(Boolean);
    };
    const IDENT = /[\w\- -￿]|\\./;
    const skipIdent = (text, i) => { while (i < text.length && IDENT.test(text[i] === "\\" ? text.slice(i, i + 2) : text[i])) i += text[i] === "\\" ? 2 : 1; return i; };
    const closing = (text, i) => {
        let depth = 0;
        for (; i < text.length; i++) {
            if (text[i] === "(") depth++;
            else if (text[i] === ")" && --depth === 0) return i;
        }
        return text.length - 1;
    };
    const compare = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
    const ELEMENT_PSEUDO = new Set(["before", "after", "first-line", "first-letter"]);
    // A selector's specificity: ids, classes (attributes, pseudo-classes),
    // types (pseudo-elements).
    const specificity = (selector) => {
        let a = 0, b = 0, c = 0;
        for (let i = 0; i < selector.length;) {
            const ch = selector[i];
            if (ch === "\\") { i += 2; continue; }
            if (ch === "#") { a++; i = skipIdent(selector, i + 1); continue; }
            if (ch === ".") { b++; i = skipIdent(selector, i + 1); continue; }
            if (ch === "[") { b++; while (i < selector.length && selector[i] !== "]") i++; i++; continue; }
            if (ch === ":") {
                const element = selector[i + 1] === ":";
                i += element ? 2 : 1;
                const start = i;
                i = skipIdent(selector, i);
                const name = selector.slice(start, i).toLowerCase();
                let args = null;
                if (selector[i] === "(") { const end = closing(selector, i); args = selector.slice(i + 1, end); i = end + 1; }
                if (element || ELEMENT_PSEUDO.has(name)) { c++; continue; }
                if (name === "where") continue;
                if (["is", "not", "has", "matches", "-webkit-any"].includes(name) && args) {
                    const best = splitList(args).map(specificity).sort(compare).pop() || [0, 0, 0];
                    a += best[0]; b += best[1]; c += best[2];
                    continue;
                }
                b++;
                if ((name === "nth-child" || name === "nth-last-child") && args) {
                    const of = args.match(/\bof\b(.*)$/i);
                    if (of) { const best = splitList(of[1]).map(specificity).sort(compare).pop() || [0, 0, 0]; a += best[0]; b += best[1]; c += best[2]; }
                }
                continue;
            }
            if (ch === "*") { i++; continue; }
            if (IDENT.test(ch)) { c++; i = skipIdent(selector, i); continue; }
            i++;
        }
        return [a, b, c];
    };
    const PSEUDO_ELEMENT = /::?(before|after|marker|placeholder|selection|first-line|first-letter|backdrop|file-selector-button)\b[^,]*$/i;
    // A selector as the forced states make it match: :hover is the
    // attribute the forced elements carry.
    const FORCED_STATE = /:(hover|active|focus-visible|focus-within|focus|visited|target)(?![\w-])/g;
    const forcedSelector = (selector) => {
        if (![...forced.values()].some((set) => set.size)) return selector;
        return selector.replace(FORCED_STATE, (all, state) => forced.get(state)?.size ? "[data-sail-force-" + state + "]" : all);
    };
    // The parts of a rule's selector this element matches, by pseudo-element.
    const matching = (node, selectorText) => {
        const found = new Map();
        for (const part of splitList(selectorText)) {
            const pseudo = part.match(PSEUDO_ELEMENT);
            const base = pseudo ? (part.slice(0, pseudo.index).trim() || "*") : part;
            try { if (!node.matches(forcedSelector(base))) continue; } catch (error) { continue; }
            const key = pseudo ? "::" + pseudo[1].toLowerCase() : "";
            const spec = specificity(part);
            const best = found.get(key);
            if (!best || compare(spec, best.spec) > 0) found.set(key, { part, spec });
        }
        return found;
    };
    // A declaration block as written: the shorthands kept (WebKit tells
    // which shorthand set each longhand).
    const declarations = (style) => {
        const out = [];
        if (typeof style.getPropertyShorthand === "function") {
            const seen = new Set();
            for (let i = 0; i < style.length; i++) {
                const longhand = style[i];
                const shorthand = style.getPropertyShorthand(longhand);
                const name = shorthand && style.getPropertyValue(shorthand) ? shorthand : longhand;
                if (seen.has(name)) continue;
                seen.add(name);
                out.push({ name, value: style.getPropertyValue(name), important: style.getPropertyPriority(name) === "important" });
            }
            return out;
        }
        for (const chunk of splitList(style.cssText || "", ";")) {
            const colon = chunk.indexOf(":");
            if (colon < 1) continue;
            const name = chunk.slice(0, colon).trim();
            let value = chunk.slice(colon + 1).trim();
            const important = /!\s*important$/i.test(value);
            if (important) value = value.replace(/!\s*important$/i, "").trim();
            out.push({ name, value, important });
        }
        return out;
    };
    const longhandCache = new Map();
    const longhands = (name) => {
        if (name.startsWith("--")) return [name];
        let list = longhandCache.get(name);
        if (!list) {
            const probe = document.createElement("div").style;
            probe.setProperty(name, "inherit");
            list = probe.length ? Array.from({ length: probe.length }, (_, i) => probe[i]) : [name];
            longhandCache.set(name, list);
        }
        return list;
    };
    const INHERITED = new Set(["border-collapse", "border-spacing", "caption-side", "color", "cursor", "direction", "empty-cells",
        "letter-spacing", "line-height", "list-style-image", "list-style-position", "list-style-type", "orphans", "quotes",
        "tab-size", "text-align", "text-align-last", "text-indent", "text-transform", "text-shadow", "text-rendering",
        "text-underline-position", "text-decoration-skip-ink", "text-wrap", "text-wrap-mode", "text-wrap-style", "visibility",
        "white-space", "white-space-collapse", "widows", "word-break", "word-spacing", "overflow-wrap", "word-wrap",
        "writing-mode", "hyphens", "caret-color", "accent-color", "color-scheme", "image-rendering", "pointer-events",
        "paint-order", "line-break", "hanging-punctuation", "ruby-position", "fill", "fill-opacity", "fill-rule", "stroke",
        "stroke-width", "stroke-opacity", "stroke-linecap", "stroke-linejoin", "stroke-dasharray", "stroke-dashoffset",
        "-webkit-font-smoothing", "-webkit-text-fill-color", "-webkit-text-stroke-color", "-webkit-text-stroke-width",
        "-webkit-line-clamp", "-webkit-user-select", "user-select", "font-palette"]);
    const inherited = (name) => name.startsWith("--") || name.startsWith("font") || name.startsWith("text-emphasis") || INHERITED.has(name);
    const fileOf = (href) => {
        try { const url = new URL(href); return url.pathname.split("/").filter(Boolean).pop() || url.host; } catch (error) { return href; }
    };
    // The page's style sheets in their order, with their key in the sources.
    const sheetsOf = (node) => {
        const root = node.getRootNode ? node.getRootNode() : document;
        const owner = root.nodeType === 11 ? root : (node.ownerDocument || document);
        // The tools' own sheets (forced states, hidden elements) are not the
        // page's; the new rules written in the tools are.
        const list = [...(owner.styleSheets || []), ...(owner.adoptedStyleSheets || [])].filter((sheet) =>
            !(sheet.ownerNode?.hasAttribute?.("data-sail-devtools") && sheet.ownerNode.id !== "sail-devtools-rules"));
        const elements = [...(node.ownerDocument || document).querySelectorAll("style, link[rel~=stylesheet]")];
        return list.map((sheet) => {
            const index = sheet.ownerNode ? elements.indexOf(sheet.ownerNode) : -1;
            const key = sheet.href || (index >= 0 ? "inline-style:" + index : "");
            const source = sheet.href ? fileOf(sheet.href) : sheet.ownerNode?.id === "sail-devtools-rules" ? "regole nuove"
                : sheet.ownerNode ? "<style>" : "foglio costruito";
            return { sheet, key, source };
        });
    };
    // Every style rule that may apply, with where it comes from.
    const collect = (rules, from, context, out, missing) => {
        for (const rule of rules) {
            const kind = rule.constructor?.name || "";
            if (kind === "CSSStyleRule") {
                out.push({ rule, from, context });
            } else if (kind === "CSSMediaRule") {
                const media = rule.media?.mediaText || "";
                let applies = true;
                try { applies = !media || matchMedia(media).matches; } catch (error) {}
                if (applies) collect(rule.cssRules, from, (context ? context + " · " : "") + "@media " + media, out, missing);
            } else if (kind === "CSSSupportsRule") {
                let applies = true;
                try { applies = CSS.supports(rule.conditionText); } catch (error) {}
                if (applies) collect(rule.cssRules, from, (context ? context + " · " : "") + "@supports " + rule.conditionText, out, missing);
            } else if (kind === "CSSImportRule") {
                if (!rule.styleSheet) continue;
                const inner = rulesOf(rule.styleSheet);
                if (inner) collect(inner, { ...from, key: rule.styleSheet.href || from.key, source: fileOf(rule.styleSheet.href || ""), ro: from.ro || readOnly(rule.styleSheet) }, context, out, missing);
                else if (rule.styleSheet.href) missing.add(rule.styleSheet.href);
            } else if (kind === "CSSLayerBlockRule") {
                collect(rule.cssRules, from, (context ? context + " · " : "") + "@layer " + (rule.name || ""), out, missing);
            } else if (kind === "CSSContainerRule") {
                collect(rule.cssRules, from, (context ? context + " · " : "") + "@container " + (rule.conditionText || ""), out, missing);
            } else if (rule.cssRules && kind !== "CSSKeyframesRule" && kind !== "CSSStartingStyleRule") {
                collect(rule.cssRules, from, context, out, missing);
            }
        }
    };
    const allRules = (node, missing) => {
        const out = [];
        for (const { sheet, key, source } of sheetsOf(node)) {
            const rules = rulesOf(sheet);
            if (!rules) { if (sheet.href) missing.add(sheet.href); continue; }
            collect(rules, { key, source, ro: readOnly(sheet) }, "", out, missing);
        }
        return out;
    };
    const register = (style, ro) => { ruleRefs.push({ style, ro }); return ruleRefs.length - 1; };
    // The rules an element matches (its pseudo-elements' too), the most
    // specific first, the later first when equal.
    const matchesFor = (node, all) => {
        const found = [];
        all.forEach((entry, order) => {
            let matched;
            try { matched = matching(node, entry.rule.selectorText); } catch (error) { return; }
            for (const [pseudo, best] of matched) found.push({ entry, order, pseudo, part: best.part, spec: best.spec });
        });
        found.sort((a, b) => compare(b.spec, a.spec) || b.order - a.order);
        return found;
    };
    // Which declaration wins each property, in the cascade's order:
    // !important first, then the element's own style, then specificity,
    // then the later one.
    const winners = (rules) => {
        const best = new Map();
        for (const rule of rules) {
            for (const decl of rule.decls) {
                if (decl.dis) continue;
                const rank = [decl.imp ? 1 : 0, rule.inline ? 1 : 0, ...rule.spec, rule.order];
                for (const longhand of longhands(decl.n)) {
                    const current = best.get(longhand);
                    // Equal: the later in the same rule.
                    if (!current || !greater(current.rank, rank)) best.set(longhand, { rank, decl });
                }
            }
        }
        return best;
    };
    const greater = (a, b) => { for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] > b[i]; return false; };
    const ruleOut = (style, info) => {
        const decls = declarations(style).map((decl) => ({ n: decl.name, v: decl.value, imp: decl.important, off: false, dis: false }));
        for (const entry of disabled.get(style) || []) {
            decls.splice(Math.min(entry.index, decls.length), 0, { n: entry.name, v: entry.value, imp: entry.important, off: false, dis: true });
        }
        return { id: register(style, info.ro), decls, ...info };
    };
    const rulesJson = (node, found, inlineStyle) => {
        const out = [];
        if (inlineStyle && node.style) {
            out.push(ruleOut(node.style, { sel: "element.style", spec: [1, 0, 0], src: "", key: "", ctx: "", ro: false, inline: true, order: 1e9 }));
        }
        for (const { entry, part, spec, order, pseudo } of found) {
            out.push(ruleOut(entry.rule.style, {
                sel: entry.rule.selectorText, part, spec, src: entry.from.source, key: entry.from.key,
                ctx: entry.context, ro: entry.from.ro, inline: false, order, pseudo,
            }));
        }
        return out;
    };
    const cascade = (node) => {
        const missing = new Set();
        const all = allRules(node, missing);
        const sections = [];
        // The element.
        const mine = matchesFor(node, all);
        const own = rulesJson(node, mine.filter((found) => !found.pseudo), true);
        const ownWinners = winners(own);
        for (const rule of own) for (const decl of rule.decls) {
            decl.off = !decl.dis && !longhands(decl.n).some((longhand) => ownWinners.get(longhand)?.decl === decl);
        }
        sections.push({ title: "", rules: own });
        // Its pseudo-elements.
        const pseudos = [...new Set(mine.filter((found) => found.pseudo).map((found) => found.pseudo))];
        for (const name of pseudos) {
            const rules = rulesJson(node, mine.filter((found) => found.pseudo === name), false);
            const best = winners(rules);
            for (const rule of rules) for (const decl of rule.decls) {
                decl.off = !decl.dis && !longhands(decl.n).some((longhand) => best.get(longhand)?.decl === decl);
            }
            sections.push({ title: "Pseudo-elemento " + name, rules });
        }
        // What its ancestors hand down.
        const taken = new Set(ownWinners.keys());
        let ancestor = node.parentElement;
        for (let depth = 0; ancestor && depth < 10; depth++, ancestor = ancestor.parentElement) {
            const rules = rulesJson(ancestor, matchesFor(ancestor, all).filter((found) => !found.pseudo), true);
            const best = winners(rules);
            const kept = [];
            for (const rule of rules) {
                const decls = rule.decls.filter((decl) => longhands(decl.n).some(inherited));
                if (!decls.length) continue;
                for (const decl of decls) {
                    decl.off = decl.dis || !longhands(decl.n).some((longhand) => inherited(longhand) && !taken.has(longhand) && best.get(longhand)?.decl === decl);
                }
                kept.push({ ...rule, decls });
            }
            for (const [longhand] of best) if (inherited(longhand)) taken.add(longhand);
            if (kept.length) sections.push({ title: "Ereditato da " + labelOf(ancestor), path: pathOf(ancestor), rules: kept });
        }
        return { sections, missing: [...missing], winners: ownWinners, own };
    };
    hidden("__sailDomRules", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "{}";
        ruleRefs = [];
        const { sections, missing } = cascade(node);
        for (const section of sections) for (const rule of section.rules) delete rule.order;
        return JSON.stringify({ sections, missing, states: forcedOn(node) });
    });
    hidden("__sailDomAddSheet", (href, text) => {
        try {
            const sheet = new CSSStyleSheet();
            sheet.replaceSync(text);
            parsedSheets.set(href, sheet);
        } catch (error) {}
        return "";
    });
    // A declaration on and off, as the box before it in Chrome.
    hidden("__sailDomToggle", (id, name, on) => {
        const ref = ruleRefs[id];
        if (!ref || ref.ro) return "";
        const list = disabled.get(ref.style) || [];
        disabled.set(ref.style, list);
        if (on) {
            const index = list.findIndex((entry) => entry.name === name);
            if (index < 0) return "";
            const [entry] = list.splice(index, 1);
            ref.style.setProperty(entry.name, entry.value, entry.important ? "important" : "");
        } else {
            const decls = declarations(ref.style);
            const index = decls.findIndex((decl) => decl.name === name);
            if (index < 0) return "";
            list.push({ ...decls[index], index });
            ref.style.removeProperty(name);
        }
        return "ok";
    });
    // A declaration written again (`name: value`), added, or taken away
    // (nothing written).
    hidden("__sailDomSetDecl", (id, old, text) => {
        const ref = ruleRefs[id];
        if (!ref || ref.ro) return "";
        const colon = text.indexOf(":");
        const name = (colon > 0 ? text.slice(0, colon) : "").trim();
        let value = colon > 0 ? text.slice(colon + 1).trim().replace(/;$/, "").trim() : "";
        const important = /!\s*important$/i.test(value);
        if (important) value = value.replace(/!\s*important$/i, "").trim();
        if (old && old !== name) ref.style.removeProperty(old);
        if (name && value) ref.style.setProperty(name, value, important ? "important" : "");
        else if (old) ref.style.removeProperty(old);
        return "ok";
    });
    // A rule of its own for the element, in Sail's sheet, to write in.
    hidden("__sailDomNewRule", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "";
        let sheet = document.getElementById("sail-devtools-rules");
        if (!sheet) {
            sheet = document.createElement("style");
            sheet.id = "sail-devtools-rules";
            sheet.setAttribute("data-sail-devtools", "");
            document.head ? document.head.appendChild(sheet) : document.documentElement.appendChild(sheet);
        }
        const selector = node.id ? "#" + CSS.escape(node.id) : node.classList.length
            ? node.tagName.toLowerCase() + "." + [...node.classList].map((name) => CSS.escape(name)).join(".") : selectorOf(node);
        sheet.sheet.insertRule(selector + " {}", sheet.sheet.cssRules.length);
        return "ok";
    });

    // Every computed property, those the element's kind would not have on
    // its own marked, and the rule that set each.
    const defaultStyles = new Map();
    const defaultsOf = (name) => {
        if (defaultStyles.has(name)) return defaultStyles.get(name);
        const values = {};
        const frame = document.createElement("iframe");
        frame.setAttribute("data-sail-devtools", "");
        Object.assign(frame.style, { position: "fixed", left: "-200px", top: "-200px", width: "100px", height: "100px", visibility: "hidden", border: "0" });
        try {
            document.documentElement.appendChild(frame);
            const doc = frame.contentDocument;
            const element = doc.createElement(name);
            doc.body.appendChild(element);
            const style = frame.contentWindow.getComputedStyle(element);
            for (let i = 0; i < style.length; i++) values[style[i]] = style.getPropertyValue(style[i]);
        } catch (error) {}
        frame.remove();
        defaultStyles.set(name, values);
        return values;
    };
    hidden("__sailDomComputed", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "[]";
        const style = viewOf(node).getComputedStyle(node);
        const defaults = defaultsOf(node.tagName.toLowerCase());
        const traced = new Map();
        // The rules' numbers stay those of the styles in view.
        const saved = ruleRefs;
        try {
            const { winners: best, own } = cascade(node);
            for (const [longhand, win] of best) {
                const rule = own.find((rule) => rule.decls.includes(win.decl));
                if (rule) traced.set(longhand, rule.sel + (rule.src ? " · " + rule.src : ""));
            }
        } catch (error) {}
        ruleRefs = saved;
        const out = [];
        for (let i = 0; i < style.length; i++) {
            const name = style[i];
            const value = style.getPropertyValue(name);
            out.push([name, value, defaults[name] === value, traced.get(name) || ""]);
        }
        out.sort((a, b) => (a[0].startsWith("-") - b[0].startsWith("-")) || a[0].localeCompare(b[0]));
        return JSON.stringify(out);
    });

    // The element's listeners, and its ancestors', as the page added them.
    let listenerRefs = [];
    const handlerText = (listener) => {
        try {
            if (typeof listener === "function") return listener.toString().replace(/\s+/g, " ").slice(0, 300);
            if (listener && typeof listener.handleEvent === "function") return "handleEvent: " + listener.handleEvent.toString().replace(/\s+/g, " ").slice(0, 280);
        } catch (error) {}
        return String(listener);
    };
    hidden("__sailDomListeners", (path) => {
        const node = at(path);
        if (!node) return "[]";
        listenerRefs = [];
        const out = [];
        const add = (target, own) => {
            for (const entry of listenersOf.get(target) || []) {
                listenerRefs.push({ target, entry });
                out.push({ id: listenerRefs.length - 1, type: entry.type, on: labelOf(target), own, capture: entry.capture,
                           once: entry.once, passive: entry.passive, src: entry.src, code: handlerText(entry.listener) });
            }
            // on… handlers, written in the HTML or set by scripts.
            try {
                for (const key in target) {
                    if (!key.startsWith("on") || typeof target[key] !== "function") continue;
                    out.push({ id: -1, type: key.slice(2), on: labelOf(target), own, capture: false, once: false, passive: false,
                               src: target.nodeType === 1 && target.hasAttribute(key) ? "attributo " + key : "proprietà " + key, code: handlerText(target[key]) });
                }
            } catch (error) {}
        };
        add(node, true);
        for (let ancestor = parentOf(node); ancestor; ancestor = parentOf(ancestor)) add(ancestor, false);
        add(document, false);
        add(window, false);
        return JSON.stringify(out);
    });
    hidden("__sailDomRemoveListener", (id) => {
        const ref = listenerRefs[id];
        if (!ref) return "";
        ref.target.removeEventListener(ref.entry.type, ref.entry.listener, { capture: ref.entry.capture });
        return "ok";
    });

    // What assistive technologies are told of the element: its role and
    // name as the ARIA rules compute them, its ARIA attributes and states.
    const IMPLICIT = { a: (node) => node.hasAttribute("href") ? "link" : "generic", area: (node) => node.hasAttribute("href") ? "link" : "generic",
        article: "article", aside: "complementary", button: "button", datalist: "listbox", dd: "definition", details: "group",
        dialog: "dialog", dt: "term", fieldset: "group", figure: "figure", form: "form", h1: "heading", h2: "heading", h3: "heading",
        h4: "heading", h5: "heading", h6: "heading", hr: "separator", img: (node) => node.getAttribute("alt") === "" ? "presentation" : "img",
        li: "listitem", main: "main", math: "math", menu: "list", meter: "meter", nav: "navigation", ol: "list", optgroup: "group",
        option: "option", output: "status", p: "paragraph", progress: "progressbar", search: "search", section: "region",
        select: (node) => node.multiple || node.size > 1 ? "listbox" : "combobox", summary: "button", table: "table", tbody: "rowgroup",
        td: "cell", textarea: "textbox", tfoot: "rowgroup", th: "columnheader", thead: "rowgroup", tr: "row", ul: "list",
        header: (node) => node.closest("article, aside, main, nav, section") ? "generic" : "banner",
        footer: (node) => node.closest("article, aside, main, nav, section") ? "generic" : "contentinfo",
        input: (node) => ({ button: "button", checkbox: "checkbox", email: "textbox", image: "button", number: "spinbutton", radio: "radio",
            range: "slider", reset: "button", search: "searchbox", submit: "button", tel: "textbox", text: "textbox", url: "textbox" })[node.type] || "textbox" };
    const roleOf = (node) => {
        const explicit = (node.getAttribute("role") || "").trim().split(/\s+/)[0];
        if (explicit) return explicit;
        const implicit = IMPLICIT[node.tagName.toLowerCase()];
        return typeof implicit === "function" ? implicit(node) : implicit || "generic";
    };
    const NAMED_BY_CONTENT = new Set(["button", "cell", "checkbox", "columnheader", "heading", "link", "menuitem", "option", "radio",
        "row", "rowheader", "switch", "tab", "tooltip", "treeitem", "listitem", "term"]);
    const textOf = (node) => (node.innerText ?? node.textContent ?? "").replace(/\s+/g, " ").trim();
    const nameOf = (node) => {
        const byIds = (node.getAttribute("aria-labelledby") || "").trim();
        if (byIds) {
            const text = byIds.split(/\s+/).map((id) => node.ownerDocument.getElementById(id)).filter(Boolean).map(textOf).join(" ").trim();
            if (text) return [text, "aria-labelledby"];
        }
        const label = (node.getAttribute("aria-label") || "").trim();
        if (label) return [label, "aria-label"];
        if (node.labels && node.labels.length) {
            const text = [...node.labels].map(textOf).join(" ").trim();
            if (text) return [text, "<label>"];
        }
        if (node.tagName === "IMG" || node.tagName === "AREA" || (node.tagName === "INPUT" && node.type === "image")) {
            const alt = node.getAttribute("alt");
            if (alt) return [alt, "alt"];
        }
        if (node.tagName === "INPUT" && ["button", "submit", "reset"].includes(node.type)) {
            return [node.value || (node.type === "submit" ? "Invia" : node.type === "reset" ? "Reimposta" : ""), "value"];
        }
        if (node.tagName === "FIELDSET") { const legend = node.querySelector(":scope > legend"); if (legend) return [textOf(legend), "<legend>"]; }
        if (node.tagName === "TABLE") { const caption = node.querySelector(":scope > caption"); if (caption) return [textOf(caption), "<caption>"]; }
        if (node.tagName === "FIGURE") { const caption = node.querySelector(":scope > figcaption"); if (caption) return [textOf(caption), "<figcaption>"]; }
        if (NAMED_BY_CONTENT.has(roleOf(node))) { const text = textOf(node); if (text) return [text.slice(0, 300), "contenuto"]; }
        const title = (node.getAttribute("title") || "").trim();
        if (title) return [title, "title"];
        const placeholder = (node.getAttribute("placeholder") || "").trim();
        if (placeholder) return [placeholder, "placeholder"];
        return ["", ""];
    };
    hidden("__sailDomA11y", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "{}";
        const style = viewOf(node).getComputedStyle(node);
        const [name, from] = nameOf(node);
        const hiddenBy = node.closest("[aria-hidden=true]") ? "aria-hidden" : style.display === "none" ? "display: none"
            : style.visibility === "hidden" ? "visibility: hidden" : node.closest("[inert]") ? "inert" : node.hidden ? "hidden" : "";
        const described = (node.getAttribute("aria-describedby") || "").trim().split(/\s+/).filter(Boolean)
            .map((id) => node.ownerDocument.getElementById(id)).filter(Boolean).map(textOf).join(" ").trim();
        const states = [];
        const state = (label, value) => { if (value !== null && value !== undefined && value !== "") states.push([label, String(value)]); };
        if ("checked" in node && ["checkbox", "radio"].includes(node.type)) state("selezionato", node.checked);
        if ("disabled" in node) state("disattivato", node.disabled || null);
        if ("required" in node) state("obbligatorio", node.required || null);
        if ("readOnly" in node && node.readOnly) state("sola lettura", true);
        if (/^H[1-6]$/.test(node.tagName)) state("livello", node.tagName[1]);
        if (node.tagName === "DETAILS") state("aperto", node.open);
        const chain = [];
        for (let ancestor = node.parentElement; ancestor && chain.length < 12; ancestor = ancestor.parentElement) {
            const role = roleOf(ancestor);
            if (role !== "generic" && role !== "paragraph") chain.unshift([role, nameOf(ancestor)[0].slice(0, 60)]);
        }
        return JSON.stringify({
            role: roleOf(node), name, from, description: described || (node.getAttribute("title") && from !== "title" ? node.getAttribute("title") : ""),
            engine: [node.computedRole ?? "", node.computedLabel ?? ""],
            aria: [...node.attributes].filter((attr) => attr.name.startsWith("aria-") || attr.name === "role" || attr.name === "tabindex").map((attr) => [attr.name, attr.value]),
            hidden: hiddenBy, focusable: node.tabIndex >= 0 && !node.disabled, states, chain,
        });
    });

    // Changes to the page, undone in turn with ⌘Z.
    const undo = [];
    const remember = (back) => { undo.push(back); if (undo.length > 100) undo.shift(); };
    hidden("__sailDomUndo", () => {
        const back = undo.pop();
        if (!back) return "";
        try { back(); } catch (error) {}
        return "ok";
    });
    hidden("__sailDomSetAttr", (path, old, text) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "";
        const equal = text.indexOf("=");
        const name = (equal > 0 ? text.slice(0, equal) : text).trim();
        let value = equal > 0 ? text.slice(equal + 1).trim() : "";
        if (/^(".*"|'.*')$/s.test(value)) value = value.slice(1, -1);
        const before = [...node.attributes].map((attr) => [attr.name, attr.value]);
        remember(() => {
            for (const attr of [...node.attributes]) if (!attr.name.startsWith("data-sail-")) node.removeAttribute(attr.name);
            for (const [key, item] of before) node.setAttribute(key, item);
        });
        if (old && old !== name) node.removeAttribute(old);
        if (name) node.setAttribute(name, value);
        return "ok";
    });
    hidden("__sailDomSetHTML", (path, html) => {
        const node = at(path);
        if (!node || node.nodeType !== 1 || node === document.documentElement) return "";
        const parent = node.parentNode, previous = node.previousSibling, next = node.nextSibling;
        node.outerHTML = html;
        remember(() => {
            let cursor = previous ? previous.nextSibling : parent.firstChild;
            while (cursor && cursor !== next) { const after = cursor.nextSibling; cursor.remove(); cursor = after; }
            parent.insertBefore(node, next);
        });
        return "ok";
    });
    hidden("__sailDomRemove", (path) => {
        const node = at(path);
        if (!node || node === document.documentElement || node.nodeType === 11) return "";
        const parent = node.parentNode, next = node.nextSibling;
        node.remove();
        remember(() => parent.insertBefore(node, next));
        return "ok";
    });
    // Hidden as Chrome's H: there but not seen.
    hidden("__sailDomHide", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "";
        if (!document.getElementById("sail-devtools-hide")) {
            const style = document.createElement("style");
            style.id = "sail-devtools-hide";
            style.setAttribute("data-sail-devtools", "");
            style.textContent = "[data-sail-hidden]{visibility:hidden!important}";
            document.documentElement.appendChild(style);
        }
        node.toggleAttribute("data-sail-hidden");
        remember(() => node.toggleAttribute("data-sail-hidden"));
        return "ok";
    });
    // The element kept in a global of the console, temp1, temp2…
    hidden("__sailDomStore", (path) => {
        const node = at(path);
        if (!node) return "";
        let index = 1;
        while (("temp" + index) in window) index++;
        window["temp" + index] = node;
        return "temp" + index;
    });

    // :hover, :focus and the others, forced on an element: the rules that
    // name them are copied with an attribute in their place.
    const FORCEABLE = ["hover", "active", "focus", "focus-visible", "focus-within", "visited", "target"];
    const forced = new Map(FORCEABLE.map((state) => [state, new Set()]));
    const forcedOn = (node) => FORCEABLE.filter((state) => forced.get(state).has(node));
    const forceRules = (rules, states, out) => {
        for (const rule of rules) {
            const kind = rule.constructor?.name || "";
            if (kind === "CSSStyleRule") {
                const pattern = new RegExp(":(" + states.join("|") + ")(?![\\w-])", "g");
                if (!pattern.test(rule.selectorText)) continue;
                out.push(rule.selectorText.replace(pattern, (all, state) => "[data-sail-force-" + state + "]") + "{" + rule.style.cssText + "}");
            } else if (kind === "CSSMediaRule") {
                const inner = [];
                forceRules(rule.cssRules, states, inner);
                if (inner.length) out.push("@media " + rule.media.mediaText + "{" + inner.join("") + "}");
            } else if (rule.cssRules && kind !== "CSSKeyframesRule") {
                forceRules(rule.cssRules, states, out);
            }
        }
    };
    hidden("__sailDomForce", (path, state, on) => {
        const node = at(path);
        if (!node || node.nodeType !== 1 || !forced.has(state)) return "[]";
        if (on) { forced.get(state).add(node); node.setAttribute("data-sail-force-" + state, ""); }
        else { forced.get(state).delete(node); node.removeAttribute("data-sail-force-" + state); }
        const states = FORCEABLE.filter((name) => forced.get(name).size);
        const css = [];
        if (states.length) {
            for (const { sheet } of sheetsOf(node)) {
                const rules = rulesOf(sheet);
                if (rules) forceRules(rules, states, css);
            }
        }
        let style = document.getElementById("sail-devtools-force");
        if (!style) {
            style = document.createElement("style");
            style.id = "sail-devtools-force";
            style.setAttribute("data-sail-devtools", "");
            document.documentElement.appendChild(style);
        }
        style.textContent = css.join("\n");
        return JSON.stringify(forcedOn(node));
    });

    // The element told in a way to find it again.
    const xpathOf = (node, short) => {
        const parts = [];
        for (; node && node.nodeType === 1; node = node.parentElement) {
            if (short && node.id) { parts.unshift("//*[@id=\"" + node.id + "\"]"); return parts.join("/"); }
            const same = node.parentElement ? [...node.parentElement.children].filter((child) => child.tagName === node.tagName) : [node];
            parts.unshift(node.tagName.toLowerCase() + (same.length > 1 ? "[" + (same.indexOf(node) + 1) + "]" : ""));
        }
        return "/" + parts.join("/");
    };
    const jsPathOf = (node) => {
        const hops = [];
        let current = node;
        while (current) {
            const root = current.getRootNode();
            hops.unshift(selectorOf(current));
            if (root.nodeType === 11 && root.host) { current = root.host; hops[0] = ".shadowRoot.querySelector(" + JSON.stringify(hops[0]) + ")"; }
            else break;
        }
        return "document.querySelector(" + JSON.stringify(selectorOf(current)) + ")" + hops.slice(1).join("");
    };
    hidden("__sailDomCopy", (path, what) => {
        const node = at(path);
        if (!node) return "";
        switch (what) {
            case "selector": return node.nodeType === 1 ? selectorOf(node) : "";
            case "jspath": return node.nodeType === 1 ? jsPathOf(node) : "";
            case "xpath": return xpathOf(node, true);
            case "fullxpath": return xpathOf(node, false);
            case "html": return node.outerHTML ?? node.textContent ?? "";
            case "inner": return node.innerHTML ?? "";
            case "text": return node.textContent ?? "";
            case "styles": {
                if (node.nodeType !== 1) return "";
                const saved = ruleRefs;
                const { winners: best } = cascade(node);
                ruleRefs = saved;
                const lines = new Map();
                for (const [, win] of best) lines.set(win.decl.n, win.decl.n + ": " + win.decl.v + (win.decl.imp ? " !important" : "") + ";");
                return [...lines.values()].join("\n");
            }
            default: return "";
        }
    });

    // Finding in the tree: words in names, attributes and text, a CSS
    // selector, an XPath. The places in the tree's order.
    const walkAll = (node, visit) => {
        visit(node);
        for (const child of kids(node)) walkAll(child, visit);
    };
    hidden("__sailDomSearch", (query) => {
        const found = new Map();
        const add = (node) => {
            if (found.size >= 2000 || !node) return;
            const element = node.nodeType === 3 ? parentOf(node) : node;
            const path = element ? pathOf(element) : null;
            if (path) found.set(path.join(","), path);
        };
        const lower = query.toLowerCase();
        walkAll(document.documentElement, (node) => {
            if (node.nodeType === 1) {
                if (node.tagName.toLowerCase().includes(lower) || attributesOf(node).some((attr) => attr.name.toLowerCase().includes(lower) || attr.value.toLowerCase().includes(lower))) add(node);
            } else if (node.nodeType === 3 || node.nodeType === 8) {
                if (node.textContent.toLowerCase().includes(lower)) add(node);
            }
        });
        try { document.querySelectorAll(query).forEach(add); } catch (error) {}
        if (/^[\/(.]/.test(query)) {
            try {
                const result = document.evaluate(query, document, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
                for (let i = 0; i < result.snapshotLength; i++) add(result.snapshotItem(i));
            } catch (error) {}
        }
        const paths = [...found.values()];
        paths.sort((a, b) => { for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i] - b[i]; return a.length - b.length; });
        return JSON.stringify(paths);
    });

    // The tree kept as the page changes: the places that changed, told
    // together a moment later.
    let watcher = null;
    const changed = new Set();
    let watchTimer = 0;
    hidden("__sailDomWatch", (on) => {
        if (on && !watcher) {
            watcher = new MutationObserver((records) => {
                for (const record of records) {
                    if (inOurs(record.target)) continue;
                    if (record.type === "attributes" && record.attributeName?.startsWith("data-sail-")) continue;
                    if (record.type === "childList" && [...record.addedNodes, ...record.removedNodes].every((node) => node.nodeType === 1 && ours(node))) continue;
                    const target = record.type === "childList" ? record.target : parentOf(record.target);
                    if (target) changed.add(target);
                }
                if (changed.size && !watchTimer) {
                    watchTimer = setTimeout(() => {
                        watchTimer = 0;
                        const paths = [];
                        for (const node of changed) {
                            const path = node === document.documentElement ? [] : pathOf(node);
                            if (path) paths.push(path);
                        }
                        changed.clear();
                        if (paths.length) push({ k: "dom", paths: paths.slice(0, 100) });
                    }, 400);
                }
            });
            watcher.observe(document.documentElement, { childList: true, subtree: true, attributes: true, characterData: true });
        } else if (!on && watcher) {
            watcher.disconnect();
            watcher = null;
        }
        return "";
    });

    hidden("__sailDomNode", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "{}";
        const style = viewOf(node).getComputedStyle(node);
        const rect = node.getBoundingClientRect();
        const sides = (prefix, suffix = "") => ["top", "right", "bottom", "left"]
            .map((side) => Math.round((parseFloat(style.getPropertyValue(prefix + side + suffix)) || 0) * 10) / 10);
        return JSON.stringify({
            tag: node.tagName.toLowerCase(), id: node.id || "",
            classes: typeof node.className === "string" ? node.className.trim() : "",
            selector: selectorOf(node), width: Math.round(rect.width * 10) / 10, height: Math.round(rect.height * 10) / 10,
            margin: sides("margin-"), border: sides("border-", "-width"), padding: sides("padding-"),
            position: style.position, boxSizing: style.boxSizing,
            attrs: attributesOf(node).map((attr) => [attr.name, attr.value.slice(0, 2000)]),
            html: node.outerHTML.slice(0, 200000),
            hidden: node.hasAttribute("data-sail-hidden"),
        });
    });

    // Sources: the page's scripts and style sheets, and their text.
    const sources = () => {
        const files = [];
        const seen = new Set();
        const add = (file) => { if (!seen.has(file.key)) { seen.add(file.key); files.push(file); } };
        add({ key: "document", url: location.href, kind: "html", inline: false, size: document.documentElement.outerHTML.length });
        [...document.scripts].forEach((script, index) => {
            if (script.src) add({ key: script.src, url: script.src, kind: "js", inline: false, size: 0 });
            else if (script.textContent.trim()) add({ key: "inline-script:" + index, url: "", kind: "js", inline: true, size: script.textContent.length });
        });
        [...document.querySelectorAll("style, link[rel~=stylesheet]")].forEach((sheet, index) => {
            if (sheet.href) add({ key: sheet.href, url: sheet.href, kind: "css", inline: false, size: 0 });
            else if (sheet.textContent.trim()) add({ key: "inline-style:" + index, url: "", kind: "css", inline: true, size: sheet.textContent.length });
        });
        performance.getEntriesByType("resource").forEach((entry) => {
            const path = entry.name.split(/[?#]/)[0].toLowerCase();
            const kind = path.endsWith(".css") ? "css" : (path.endsWith(".js") || path.endsWith(".mjs") || entry.initiatorType === "script") ? "js" : null;
            if (kind) add({ key: entry.name, url: entry.name, kind, inline: false, size: entry.decodedBodySize || 0 });
        });
        return JSON.stringify(files);
    };
    const source = (key) => {
        const send = (text, error) => push({ k: "source", key, text: text ? text.slice(0, 3000000) : "", error: error || "" });
        if (key === "document") { send(document.documentElement.outerHTML); return ""; }
        const inline = key.match(/^inline-(script|style):(\d+)$/);
        if (inline) {
            const list = inline[1] === "script" ? [...document.scripts] : [...document.querySelectorAll("style, link[rel~=stylesheet]")];
            send(list[Number(inline[2])]?.textContent || "");
            return "";
        }
        fetch(key, { cache: "force-cache" }).then((response) => response.text()).then((text) => send(text), (error) => send("", String(error)));
        return "";
    };

    // Performance: the load's phases, the vitals, what the page is made of.
    const perf = () => {
        const navigation = performance.getEntriesByType("navigation")[0];
        const paint = Object.fromEntries(performance.getEntriesByType("paint").map((entry) => [entry.name, entry.startTime]));
        const kinds = {};
        performance.getEntriesByType("resource").forEach((entry) => {
            const path = entry.name.split(/[?#]/)[0].toLowerCase();
            const extension = path.slice(path.lastIndexOf(".") + 1);
            let kind = "altro";
            if (["js", "mjs"].includes(extension) || entry.initiatorType === "script") kind = "script";
            else if (extension === "css" || entry.initiatorType === "link") kind = "stili";
            else if (["png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico"].includes(extension) || entry.initiatorType === "img") kind = "immagini";
            else if (["woff", "woff2", "ttf", "otf"].includes(extension)) kind = "font";
            else if (["fetch", "xmlhttprequest", "beacon"].includes(entry.initiatorType)) kind = "fetch";
            else if (["mp4", "webm", "m3u8", "mp3", "ts"].includes(extension)) kind = "media";
            kinds[kind] = kinds[kind] || { count: 0, bytes: 0 };
            kinds[kind].count += 1;
            kinds[kind].bytes += entry.transferSize || entry.decodedBodySize || 0;
        });
        let nodes = 0, depth = 0, widest = 0;
        const walk = (node, level) => {
            nodes += 1;
            depth = Math.max(depth, level);
            widest = Math.max(widest, node.children.length);
            for (const child of node.children) walk(child, level + 1);
        };
        walk(document.documentElement, 1);
        const phase = (from, to) => navigation && navigation[to] && navigation[from] !== undefined ? Math.max(0, navigation[to] - navigation[from]) : 0;
        return JSON.stringify({
            nav: navigation ? {
                redirect: phase("redirectStart", "redirectEnd"),
                dns: phase("domainLookupStart", "domainLookupEnd"),
                connect: phase("connectStart", "connectEnd"),
                tls: navigation.secureConnectionStart > 0 ? phase("secureConnectionStart", "connectEnd") : 0,
                wait: phase("requestStart", "responseStart"),
                download: phase("responseStart", "responseEnd"),
                dom: phase("responseEnd", "domInteractive"),
                dcl: navigation.domContentLoadedEventEnd,
                load: navigation.loadEventEnd || navigation.duration,
                ttfb: navigation.responseStart,
                transfer: navigation.transferSize, decoded: navigation.decodedBodySize,
                protocol: navigation.nextHopProtocol || "", type: navigation.type,
            } : null,
            fcp: paint["first-contentful-paint"] ?? null,
            fp: paint["first-paint"] ?? null,
            lcp: vitals.lcp, lcpElement: vitals.lcpElement, cls: vitals.cls, inp: vitals.inp || null,
            kinds, nodes, depth, widest,
            viewport: [innerWidth, innerHeight, devicePixelRatio],
            images: document.images.length, scripts: document.scripts.length,
            frames: window.frames.length,
        });
    };
    const fps = () => {
        let frames = 0, worst = 0, last = performance.now();
        const start = last;
        const tick = (now) => {
            frames += 1;
            worst = Math.max(worst, now - last);
            last = now;
            if (now - start < 1500) requestAnimationFrame(tick);
            else push({ k: "fps", fps: Math.round(frames * 1000 / (now - start)), worst: Math.round(worst) });
        };
        requestAnimationFrame(tick);
        return "";
    };

    // The live monitor: frames drawn since the last reading, elements,
    // listeners, frames. It stops by itself when no one reads it.
    let monitor = null;
    hidden("__sailMonitor", (on) => {
        if (on && !monitor) {
            const now = performance.now();
            monitor = { frames: 0, since: now, read: now };
            const tick = () => {
                if (!monitor) return;
                if (performance.now() - monitor.read > 4000) { monitor = null; return; }
                monitor.frames += 1;
                requestAnimationFrame(tick);
            };
            requestAnimationFrame(tick);
        } else if (!on) {
            monitor = null;
        }
        return "";
    });
    hidden("__sailMonitorRead", () => {
        const now = performance.now();
        let fps = null;
        if (monitor) {
            fps = Math.round(monitor.frames * 1000 / Math.max(1, now - monitor.since));
            monitor.frames = 0;
            monitor.since = now;
            monitor.read = now;
        }
        return JSON.stringify({ fps, nodes: document.getElementsByTagName("*").length, listeners: listenerCount, frames: window.frames.length });
    });

    // Application: the site's storage, databases, caches and workers.
    const application = () => {
        const entries = (store) => { try { return Object.keys(store).slice(0, 500).map((key) => [key, String(store.getItem(key)).slice(0, 2000)]); } catch (error) { return []; } };
        const data = {
            local: entries(localStorage), session: entries(sessionStorage),
            manifest: document.querySelector("link[rel=manifest]")?.href || "",
            idb: [], caches: [], workers: [],
            origin: location.origin, secure: window.isSecureContext, isolated: !!window.crossOriginIsolated,
        };
        const tasks = [];
        if (navigator.storage?.estimate) tasks.push(navigator.storage.estimate().then((estimate) => { data.usage = estimate.usage || 0; data.quota = estimate.quota || 0; }, () => {}));
        if (navigator.storage?.persisted) tasks.push(navigator.storage.persisted().then((persisted) => { data.persisted = persisted; }, () => {}));
        if (data.manifest) tasks.push(fetch(data.manifest, { credentials: "include" }).then((response) => response.json()).then((json) => { data.manifestData = json; }, () => {}));
        if (indexedDB.databases) tasks.push(indexedDB.databases().then((list) => { data.idb = list.map((db) => ({ name: db.name, version: db.version })); }, () => {}));
        if (window.caches) tasks.push(caches.keys().then((names) => Promise.all(names.map((name) => caches.open(name).then((cache) => cache.keys()).then((keys) => ({ name, count: keys.length }))))).then((list) => { data.caches = list; }, () => {}));
        if (navigator.serviceWorker) tasks.push(navigator.serviceWorker.getRegistrations().then((list) => {
            data.workers = list.map((registration) => {
                const worker = registration.active || registration.waiting || registration.installing;
                return { scope: registration.scope, state: worker ? worker.state : "", script: worker ? worker.scriptURL : "" };
            });
        }, () => {}));
        Promise.all(tasks).then(() => push({ k: "app", data }));
        return "";
    };
    // A value of the storage written (its key renamed, or a new one).
    hidden("__sailAppSet", (kind, old, key, value) => {
        const store = kind === "session" ? sessionStorage : localStorage;
        try {
            if (old && old !== key) store.removeItem(old);
            if (key) store.setItem(key, value);
        } catch (error) {}
        application();
        return "";
    });
    // A database's stores (without making it, if it is not there).
    hidden("__sailIdb", (name) => {
        const request = indexedDB.open(name);
        request.onupgradeneeded = () => request.transaction.abort();
        request.onerror = () => push({ k: "idb", db: name, stores: [], error: String(request.error) });
        request.onsuccess = () => {
            const db = request.result;
            const names = [...db.objectStoreNames];
            const stores = [];
            if (!names.length) { push({ k: "idb", db: name, stores }); db.close(); return; }
            const transaction = db.transaction(names, "readonly");
            let pending = names.length;
            const done = () => { if (--pending === 0) { push({ k: "idb", db: name, stores }); db.close(); } };
            for (const storeName of names) {
                const store = transaction.objectStore(storeName);
                const info = { name: storeName, keyPath: store.keyPath == null ? "" : String(store.keyPath), auto: store.autoIncrement, indexes: [...store.indexNames], count: 0 };
                stores.push(info);
                const counting = store.count();
                counting.onsuccess = () => { info.count = counting.result; done(); };
                counting.onerror = done;
            }
        };
        return "";
    });
    // A store's first records: key and value as the console tells them.
    hidden("__sailIdbRecords", (name, storeName) => {
        const request = indexedDB.open(name);
        request.onupgradeneeded = () => request.transaction.abort();
        request.onsuccess = () => {
            const db = request.result;
            const records = [];
            const finish = (error) => { push({ k: "idb-records", db: name, store: storeName, records, error: error ? String(error) : "" }); db.close(); };
            try {
                const cursor = db.transaction(storeName, "readonly").objectStore(storeName).openCursor();
                cursor.onsuccess = () => {
                    const at = cursor.result;
                    if (at && records.length < 200) { records.push([show(at.key, 1), show(at.value, 1).slice(0, 3000)]); at.continue(); }
                    else finish();
                };
                cursor.onerror = () => finish(cursor.error);
            } catch (error) { finish(error); }
        };
        return "";
    });
    // A cache's answers: address, method, status, type, size.
    hidden("__sailCache", (name) => {
        caches.open(name).then((cache) => cache.keys().then((requests) => Promise.all(requests.slice(0, 300).map((request) => cache.match(request).then((response) => ({
            url: request.url, method: request.method, status: response ? response.status : 0,
            type: response ? response.headers.get("content-type") || "" : "",
            size: response ? Number(response.headers.get("content-length") || 0) : 0,
            date: response ? response.headers.get("date") || "" : "",
        }))))))
            .then((entries) => push({ k: "cache", name, entries }), (error) => push({ k: "cache", name, entries: [], error: String(error) }));
        return "";
    });
    hidden("__sailCacheDelete", (name, url) => {
        caches.open(name).then((cache) => cache.delete(url)).then(() => window.__sailCache(name), () => window.__sailCache(name));
        return "";
    });
    hidden("__sailWorkerUpdate", (scope) => {
        navigator.serviceWorker.getRegistrations()
            .then((list) => Promise.all(list.filter((registration) => registration.scope === scope).map((registration) => registration.update())))
            .then(() => application(), () => application());
        return "";
    });
    const forget = (kind, key) => {
        const done = () => application();
        try {
            if (kind === "local") key === null ? localStorage.clear() : localStorage.removeItem(key);
            else if (kind === "session") key === null ? sessionStorage.clear() : sessionStorage.removeItem(key);
            else if (kind === "idb") { const request = indexedDB.deleteDatabase(key); request.onsuccess = request.onerror = request.onblocked = done; return ""; }
            else if (kind === "cache") { caches.delete(key).then(done, done); return ""; }
            else if (kind === "worker") {
                navigator.serviceWorker.getRegistrations().then((list) => Promise.all(list.filter((registration) => registration.scope === key).map((registration) => registration.unregister()))).then(done, done);
                return "";
            }
        } catch (error) {}
        done();
        return "";
    };

    // Security: what the page itself says.
    const security = () => {
        const page = location.protocol === "https:";
        const insecure = (url) => url && url.startsWith("http:");
        return JSON.stringify({
            csp: document.querySelector("meta[http-equiv='Content-Security-Policy' i]")?.content || "",
            referrer: document.querySelector("meta[name=referrer]")?.content || "",
            insecureForms: [...document.forms].filter((form) => insecure(form.action)).length,
            passwordOnHttp: !page && !!document.querySelector("input[type=password]"),
            mixed: page ? performance.getEntriesByType("resource").filter((entry) => insecure(entry.name)).map((entry) => entry.name).slice(0, 50) : [],
            iframes: [...document.querySelectorAll("iframe")].map((frame) => frame.src).filter(Boolean).slice(0, 30),
            externalScripts: [...document.scripts].map((script) => script.src).filter((src) => src && new URL(src).hostname !== location.hostname).slice(0, 60),
        });
    };

    // Checks, as a quick audit: accessibility, search engines, good habits.
    const audit = () => {
        const visible = (node) => { const rect = node.getBoundingClientRect(); return rect.width > 0 && rect.height > 0 && getComputedStyle(node).visibility !== "hidden"; };
        const named = (node) => (node.getAttribute("aria-label") || node.getAttribute("title") || node.textContent || "").trim()
            || node.querySelector("img[alt]:not([alt=''])") || node.getAttribute("aria-labelledby");
        const report = [];
        const check = (group, id, title, failing, advice) => {
            const list = failing.filter(Boolean);
            report.push({ group, id, title, advice, count: list.length,
                          examples: list.slice(0, 8).map((node) => ({ path: pathOf(node), label: selectorOf(node) })) });
        };
        const flag = (group, id, title, ok, advice) => report.push({ group, id, title, advice, count: ok ? 0 : 1, examples: [] });
        const all = (selector) => [...document.querySelectorAll(selector)];

        check("Accessibilità", "img-alt", "Immagini con un testo alternativo", all("img").filter((img) => !img.hasAttribute("alt") && visible(img)), "Ogni immagine ha bisogno di alt, vuoto se è decorativa.");
        check("Accessibilità", "button-name", "Pulsanti con un nome", all("button, [role=button]").filter((node) => visible(node) && !named(node)), "Un pulsante senza testo né aria-label non si legge con VoiceOver.");
        check("Accessibilità", "link-name", "Link con un testo", all("a[href]").filter((node) => visible(node) && !named(node)), "Un link vuoto non dice dove porta.");
        check("Accessibilità", "label", "Campi con un'etichetta", all("input:not([type=hidden]):not([type=submit]):not([type=button]), select, textarea").filter((field) =>
            visible(field) && !(field.id && document.querySelector("label[for='" + CSS.escape(field.id) + "']")) && !field.closest("label")
            && !field.getAttribute("aria-label") && !field.getAttribute("aria-labelledby") && !field.getAttribute("placeholder")), "Collega ogni campo a un label o dagli aria-label.");
        const ids = {};
        all("[id]").forEach((node) => { ids[node.id] = (ids[node.id] || 0) + 1; });
        check("Accessibilità", "duplicate-id", "Identificativi unici", all("[id]").filter((node) => ids[node.id] > 1), "Due elementi con lo stesso id confondono gli strumenti e i lettori di schermo.");
        flag("Accessibilità", "lang", "La lingua della pagina è dichiarata", !!document.documentElement.lang, "Aggiungi lang a <html>, per esempio lang=\"it\".");
        let level = 0;
        check("Accessibilità", "headings", "Titoli in ordine", all("h1, h2, h3, h4, h5, h6").filter((heading) => {
            const next = Number(heading.tagName[1]);
            const skipped = level && next > level + 1;
            level = next;
            return skipped;
        }), "Da un h2 non saltare a un h4: i titoli fanno da indice.");
        const luminance = (rgb) => {
            const [r, g, b] = rgb.map((value) => { value /= 255; return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4; });
            return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        const color = (text) => (text.match(/[\d.]+/g) || []).map(Number);
        const background = (node) => {
            while (node && node.nodeType === 1) {
                const value = color(getComputedStyle(node).backgroundColor);
                if (value.length >= 3 && (value.length < 4 || value[3] > 0.9)) return value;
                if (getComputedStyle(node).backgroundImage !== "none") return null;
                node = node.parentElement;
            }
            return [255, 255, 255];
        };
        const texts = all("p, span, a, li, td, label, button, h1, h2, h3, h4, small").filter((node) =>
            visible(node) && [...node.childNodes].some((child) => child.nodeType === 3 && child.textContent.trim())).slice(0, 600);
        check("Accessibilità", "contrast", "Testo leggibile sul suo sfondo", texts.filter((node) => {
            const back = background(node);
            if (!back) return false;
            const front = color(getComputedStyle(node).color);
            if (front.length < 3) return false;
            const [light, dark] = [luminance(front.slice(0, 3)), luminance(back.slice(0, 3))].sort((a, b) => b - a);
            const ratio = (light + 0.05) / (dark + 0.05);
            const size = parseFloat(getComputedStyle(node).fontSize);
            return ratio < (size >= 24 ? 3 : 4.5);
        }), "Il contrasto fra testo e sfondo è sotto 4,5:1 (3:1 per i testi grandi).");

        flag("SEO", "title", "La pagina ha un titolo", document.title.trim().length > 0, "Aggiungi <title>.");
        flag("SEO", "title-length", "Titolo di lunghezza giusta", document.title.length >= 10 && document.title.length <= 65, "Fra 10 e 65 caratteri si legge intero nei risultati.");
        flag("SEO", "description", "C'è una descrizione", !!document.querySelector("meta[name=description]")?.content, "Aggiungi <meta name=\"description\">.");
        flag("SEO", "viewport", "Pagina adatta ai telefoni", !!document.querySelector("meta[name=viewport]"), "Aggiungi <meta name=\"viewport\" content=\"width=device-width\">.");
        flag("SEO", "h1", "Un solo titolo principale", all("h1").length === 1, "La pagina ha " + all("h1").length + " h1: ne serve uno.");
        flag("SEO", "canonical", "Indirizzo canonico", !!document.querySelector("link[rel=canonical]"), "Aggiungi <link rel=\"canonical\">.");
        flag("SEO", "indexable", "La pagina si può indicizzare", !/noindex/i.test(document.querySelector("meta[name=robots]")?.content || ""), "La pagina chiede ai motori di non indicizzarla (noindex).");

        flag("Buone pratiche", "https", "Pagina su HTTPS", location.protocol === "https:", "Servi la pagina su HTTPS.");
        flag("Buone pratiche", "doctype", "Dichiara <!doctype html>", !!document.doctype, "Senza doctype il browser va in modalità quirks.");
        flag("Buone pratiche", "charset", "Dichiara la codifica", !!document.querySelector("meta[charset], meta[http-equiv='Content-Type' i]"), "Aggiungi <meta charset=\"utf-8\">.");
        check("Buone pratiche", "image-size", "Immagini non più grandi del necessario", all("img").filter((img) => {
            const rect = img.getBoundingClientRect();
            return visible(img) && img.naturalWidth > rect.width * 2.5 * devicePixelRatio / 2 && img.naturalWidth > 600;
        }), "Immagini molto più grandi di come si vedono: pesano senza motivo.");
        check("Buone pratiche", "image-dimensions", "Immagini con larghezza e altezza", all("img").filter((img) => visible(img) && !img.getAttribute("width") && !img.getAttribute("height") && !img.style.aspectRatio), "Senza dimensioni la pagina salta mentre le immagini arrivano.");
        check("Buone pratiche", "blank-links", "Link esterni con noopener", all("a[target=_blank]").filter((link) => !/noopener|noreferrer/.test(link.rel)), "target=_blank senza rel=noopener lascia alla pagina aperta un accesso a questa.");
        flag("Buone pratiche", "dom-size", "Pagina di dimensioni ragionevoli", document.getElementsByTagName("*").length < 1500, "La pagina ha " + document.getElementsByTagName("*").length + " elementi: oltre 1500 rallenta.");
        return JSON.stringify(report);
    };

    hidden("__sailSources", sources);
    hidden("__sailSource", source);
    hidden("__sailPerf", perf);
    hidden("__sailFps", fps);
    hidden("__sailApp", application);
    hidden("__sailAppForget", forget);
    hidden("__sailSecurity", security);
    hidden("__sailAudit", audit);

    // Rendering: the page as someone with a color vision deficiency (or
    // blurred sight) sees it, as an SVG filter on the whole page.
    const VISION = {
        protanopia: "0.567 0.433 0 0 0 0.558 0.442 0 0 0 0 0.242 0.758 0 0 0 0 0 1 0",
        deuteranopia: "0.625 0.375 0 0 0 0.7 0.3 0 0 0 0 0.3 0.7 0 0 0 0 0 1 0",
        tritanopia: "0.95 0.05 0 0 0 0 0.433 0.567 0 0 0 0.475 0.525 0 0 0 0 0 1 0",
        achromatopsia: "0.299 0.587 0.114 0 0 0.299 0.587 0.114 0 0 0.299 0.587 0.114 0 0 0 0 0 1 0",
    };
    // The filters on the whole page: a sight, and the colors turned
    // around (dark made light and the other way, the pictures kept).
    let visionOn = false;
    let inverted = false;
    // The color the page is painted on: its own, or the body's, or white.
    const pageBackground = () => {
        for (const node of [document.documentElement, document.body]) {
            if (!node) continue;
            const color = getComputedStyle(node).backgroundColor;
            if (color && color !== "transparent" && !/rgba\(.*,\s*0\)$/.test(color)) return color;
        }
        return "#fff";
    };
    const pageFilters = () => {
        document.getElementById("sail-devtools-vision-style")?.remove();
        const background = pageBackground();
        let style = null;
        const parts = [];
        if (visionOn) parts.push("url(#sail-vision)");
        if (inverted) parts.push("invert(1) hue-rotate(180deg)");
        if (!parts.length) { style?.remove(); return; }
        if (!style) {
            style = document.createElement("style");
            style.id = "sail-devtools-vision-style";
            style.setAttribute("data-sail-devtools", "");
            document.documentElement.appendChild(style);
        }
        // The page's box covers the window, painted with the page's color,
        // or what is under it would stay as it was.
        style.textContent = "html{filter:" + parts.join(" ") + "!important;background-color:" + background + "!important;min-height:100%}"
            + (inverted ? "img,video,picture,canvas,iframe,embed,object,svg image,[style*='background-image']{filter:invert(1) hue-rotate(180deg)!important}" : "");
    };
    hidden("__sailInvert", (on) => { inverted = !!on; pageFilters(); return ""; });
    hidden("__sailVision", (kind) => {
        document.getElementById("sail-devtools-vision")?.remove();
        visionOn = false;
        pageFilters();
        if (!kind || (kind !== "blur" && !VISION[kind])) return "";
        const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        svg.id = "sail-devtools-vision";
        svg.setAttribute("data-sail-devtools", "");
        svg.setAttribute("style", "position:absolute;width:0;height:0;pointer-events:none");
        const filter = document.createElementNS("http://www.w3.org/2000/svg", "filter");
        filter.id = "sail-vision";
        if (kind === "blur") {
            const blur = document.createElementNS("http://www.w3.org/2000/svg", "feGaussianBlur");
            blur.setAttribute("stdDeviation", "2");
            filter.appendChild(blur);
        } else {
            const matrix = document.createElementNS("http://www.w3.org/2000/svg", "feColorMatrix");
            matrix.setAttribute("type", "matrix");
            matrix.setAttribute("values", VISION[kind]);
            filter.appendChild(matrix);
        }
        svg.appendChild(filter);
        document.documentElement.appendChild(svg);
        visionOn = true;
        pageFilters();
        return "";
    });

    // Which of the emulated preferences the page has styles for: one that
    // has none decides by itself (Google, by its own setting).
    hidden("__sailRenderCheck", () => {
        const found = { scheme: 0, print: 0, motion: 0, contrast: 0, transparency: 0, unread: 0 };
        const look = (text) => {
            if (/prefers-color-scheme/i.test(text)) found.scheme++;
            if (/\bprint\b/i.test(text)) found.print++;
            if (/prefers-reduced-motion/i.test(text)) found.motion++;
            if (/prefers-contrast/i.test(text)) found.contrast++;
            if (/prefers-reduced-transparency/i.test(text)) found.transparency++;
        };
        const walk = (rules) => {
            for (const rule of rules) {
                if (rule.media?.mediaText) look(rule.media.mediaText);
                if (rule.cssRules) walk(rule.cssRules);
            }
        };
        for (const { sheet } of sheetsOf(document.documentElement)) {
            try { if (sheet.media?.mediaText) look(sheet.media.mediaText); } catch (error) {}
            const rules = rulesOf(sheet);
            if (rules) walk(rules); else found.unread++;
        }
        // Light and dark both declared: the browser adapts the page's colors.
        const declared = (getComputedStyle(document.documentElement).colorScheme || "")
            + " " + [...document.querySelectorAll("meta[name=color-scheme]")].map((meta) => meta.content).join(" ");
        if (/dark/.test(declared) && /light/.test(declared)) found.scheme++;
        return JSON.stringify(found);
    });

    // Rendering: a user preference the page reads in its CSS and with
    // matchMedia (reduced motion, more contrast…), as if it were set. The
    // rules for it are copied to apply always.
    const emulated = new Map();
    const nativeMatchMedia = window.matchMedia;
    const withEmulated = (query) => {
        let out = String(query);
        for (const [feature, value] of emulated) {
            const pattern = new RegExp("\\(\\s*" + feature + "\\s*:\\s*([\\w-]+)\\s*\\)", "gi");
            out = out.replace(pattern, (all, wanted) => wanted.toLowerCase() === value ? "(min-width: 0px)" : "(max-width: 0px)");
        }
        return out;
    };
    window.matchMedia = function (query) { return nativeMatchMedia.call(this, emulated.size ? withEmulated(query) : query); };
    const emulateRules = (rules, out) => {
        for (const rule of rules) {
            const kind = rule.constructor?.name || "";
            if (kind === "CSSMediaRule") {
                const media = rule.media.mediaText;
                const changed = withEmulated(media);
                if (changed !== media) {
                    let applies = false;
                    try { applies = nativeMatchMedia.call(window, changed).matches; } catch (error) {}
                    if (applies) out.push([...rule.cssRules].map((inner) => inner.cssText).join("\n"));
                } else {
                    emulateRules(rule.cssRules, out);
                }
            } else if (rule.cssRules && kind !== "CSSKeyframesRule" && kind !== "CSSStyleRule") {
                emulateRules(rule.cssRules, out);
            }
        }
    };
    hidden("__sailEmulate", (feature, value) => {
        if (value) emulated.set(feature, value); else emulated.delete(feature);
        const css = [];
        if (emulated.size) {
            for (const { sheet } of sheetsOf(document.documentElement)) {
                const rules = rulesOf(sheet);
                if (rules) emulateRules(rules, css);
            }
        }
        let style = document.getElementById("sail-devtools-emulate");
        if (!style) {
            style = document.createElement("style");
            style.id = "sail-devtools-emulate";
            style.setAttribute("data-sail-devtools", "");
            document.documentElement.appendChild(style);
        }
        style.textContent = css.join("\n");
        return "";
    });

    // Rendering: lines around every element, to see the layout.
    hidden("__sailOutlines", (on) => {
        let style = document.getElementById("sail-devtools-outlines");
        if (on && !style) {
            style = document.createElement("style");
            style.id = "sail-devtools-outlines";
            style.setAttribute("data-sail-devtools", "");
            style.textContent = "*:not([data-sail-devtools]){outline:1px solid rgba(255,80,160,.45)!important;outline-offset:-1px!important}";
            document.documentElement.appendChild(style);
        } else if (!on && style) {
            style.remove();
        }
        return "";
    });
})();
