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
            const handler = window.webkit?.messageHandlers?.sailDevtools;
            if (handler) handler.postMessage("devtools:" + JSON.stringify(batch));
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
    const nativeAdd = EventTarget.prototype.addEventListener;
    const nativeRemove = EventTarget.prototype.removeEventListener;
    // The tools' own listeners, kept out of the page's.
    const listen = (target, ...args) => nativeAdd.apply(target, args);
    const unlisten = (target, ...args) => nativeRemove.apply(target, args);
    const captureOf = (options) => typeof options === "boolean" ? options : !!options?.capture;
    EventTarget.prototype.addEventListener = function (type, listener, options) {
        try {
            // The page's own: the tools' listeners come from no address.
            const src = listener ? caller() : "";
            if (src) {
                const list = listenersOf.get(this) || [];
                const capture = captureOf(options);
                if (!list.some((entry) => entry.type === type && entry.listener === listener && entry.capture === capture)) {
                    list.push({ type: String(type), listener, capture, once: !!options?.once, passive: !!options?.passive, src });
                    listenersOf.set(this, list);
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
            if (index >= 0) list.splice(index, 1);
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
    // indices from <html>), the box over the one under the pointer, the
    // picker, and what one element is.
    const kids = (node) => [...node.childNodes].filter((child) =>
        (child.nodeType === 1 && !child.hasAttribute("data-sail-devtools"))
        || child.nodeType === 8
        || (child.nodeType === 3 && child.textContent.trim()));
    const at = (path) => {
        let node = document.documentElement;
        for (const index of path || []) {
            node = node && kids(node)[index];
        }
        return node || null;
    };
    const pathOf = (node) => {
        const path = [];
        while (node && node !== document.documentElement) {
            const parent = node.parentNode;
            if (!parent) return null;
            const index = kids(parent).indexOf(node);
            if (index < 0) return null;
            path.unshift(index);
            node = parent;
        }
        return node ? path : null;
    };
    const summary = (node, index) => {
        if (node.nodeType === 3) return { i: index, t: "text", text: node.textContent.trim().replace(/\s+/g, " ").slice(0, 200) };
        if (node.nodeType === 8) return { i: index, t: "comment", text: node.textContent.trim().slice(0, 120) };
        const children = kids(node);
        const only = children.length === 1 && children[0].nodeType === 3 ? children[0].textContent.trim().replace(/\s+/g, " ").slice(0, 80) : null;
        return {
            i: index, t: "el", tag: node.tagName.toLowerCase(),
            attrs: [...node.attributes].slice(0, 8).map((attr) => [attr.name, attr.value.slice(0, 120)]),
            n: children.length, inline: only,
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

    let box = null;
    let tag = null;
    const mark = (node) => {
        if (!node || node.nodeType !== 1) { box?.remove(); return; }
        if (!box) {
            box = document.createElement("div");
            box.setAttribute("data-sail-devtools", "");
            Object.assign(box.style, {
                position: "fixed", zIndex: "2147483647", pointerEvents: "none", boxSizing: "border-box",
                background: "rgba(80, 130, 255, 0.16)", outline: "1.5px solid rgba(110, 150, 255, 0.95)",
                borderRadius: "3px", transition: "all 70ms ease-out",
            });
            tag = document.createElement("div");
            Object.assign(tag.style, {
                position: "absolute", left: "0", top: "-24px", padding: "3px 7px", borderRadius: "6px",
                font: "11px/1.3 -apple-system, sans-serif", whiteSpace: "nowrap",
                background: "#0b1426", color: "#dfe6f5", boxShadow: "0 2px 8px rgba(0,0,0,0.35)",
            });
            box.appendChild(tag);
        }
        const rect = node.getBoundingClientRect();
        Object.assign(box.style, { left: rect.left + "px", top: rect.top + "px", width: rect.width + "px", height: rect.height + "px" });
        const classes = typeof node.className === "string" && node.className.trim()
            ? "." + node.className.trim().split(/\s+/).slice(0, 2).join(".") : "";
        let name = node.tagName.toLowerCase() + (node.id ? "#" + node.id : "") + classes;
        if (name.length > 48) name = name.slice(0, 47) + "…";
        tag.textContent = name + "  " + Math.round(rect.width) + " × " + Math.round(rect.height);
        tag.style.top = rect.top < 28 ? rect.height + 4 + "px" : "-24px";
        if (!box.isConnected) document.documentElement.appendChild(box);
    };

    let picking = false;
    const over = (event) => mark(event.target);
    const chosen = (event) => {
        event.preventDefault();
        event.stopPropagation();
        stop();
        push({ k: "pick", path: pathOf(event.target) });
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
    hidden("__sailDomPathAt", (x, y) => JSON.stringify(pathOf(document.elementFromPoint(x, y))));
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
            setTimeout(() => mark(node), 350);
        }
        return "";
    });
    hidden("__sailDomNode", (path) => {
        const node = at(path);
        if (!node || node.nodeType !== 1) return "{}";
        const style = getComputedStyle(node);
        const rect = node.getBoundingClientRect();
        const sides = (prefix, suffix = "") => ["top", "right", "bottom", "left"]
            .map((side) => Math.round((parseFloat(style.getPropertyValue(prefix + side + suffix)) || 0) * 10) / 10);
        const wanted = ["display", "position", "box-sizing", "width", "height", "margin", "padding", "border",
            "border-radius", "color", "background-color", "background-image", "font-family", "font-size",
            "font-weight", "line-height", "letter-spacing", "text-align", "opacity", "z-index", "overflow",
            "flex-direction", "flex-wrap", "justify-content", "align-items", "gap", "grid-template-columns",
            "top", "left", "transform", "transition", "box-shadow", "cursor", "visibility"];
        const quiet = new Set(["none", "normal", "auto", "0px", "visible", "static", "0s ease 0s", "rgba(0, 0, 0, 0)", "start", "nowrap", ""]);
        const styles = wanted.map((name) => [name, style.getPropertyValue(name)]).filter(([, value]) => !quiet.has(value));
        return JSON.stringify({
            tag: node.tagName.toLowerCase(), id: node.id || "",
            classes: typeof node.className === "string" ? node.className.trim() : "",
            selector: selectorOf(node), width: Math.round(rect.width * 10) / 10, height: Math.round(rect.height * 10) / 10,
            margin: sides("margin-"), border: sides("border-", "-width"), padding: sides("padding-"),
            styles, attrs: [...node.attributes].map((attr) => [attr.name, attr.value.slice(0, 500)]),
            html: node.outerHTML.slice(0, 100000),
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

    // Application: the site's storage, databases, caches and workers.
    const application = () => {
        const entries = (store) => { try { return Object.keys(store).slice(0, 500).map((key) => [key, String(store.getItem(key)).slice(0, 2000)]); } catch (error) { return []; } };
        const data = {
            local: entries(localStorage), session: entries(sessionStorage),
            manifest: document.querySelector("link[rel=manifest]")?.href || "",
            idb: [], caches: [], workers: [],
        };
        const tasks = [];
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
