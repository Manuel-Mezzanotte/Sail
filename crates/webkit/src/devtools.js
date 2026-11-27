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
            if (value instanceof Error) return value.name + ": " + value.message + (value.stack ? "\n" + value.stack : "");
            if (typeof Element !== "undefined" && value instanceof Element) {
                const classes = typeof value.className === "string" && value.className.trim()
                    ? "." + value.className.trim().split(/\s+/).join(".") : "";
                return "<" + value.tagName.toLowerCase() + (value.id ? "#" + value.id : "") + classes + ">";
            }
            if (value instanceof Promise) return "Promise";
            if (value instanceof Map) return "Map(" + value.size + ")";
            if (value instanceof Set) return "Set(" + value.size + ")";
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

    // Where a console call came from: the first page script on the stack.
    const caller = () => {
        const lines = (new Error().stack || "").split("\n").slice(2);
        for (const line of lines) {
            const found = line.match(/(https?:\/\/[^\s)]+)/);
            if (found) return found[1];
        }
        return "";
    };

    push({ k: "page", url: location.href });

    for (const level of ["log", "info", "warn", "error", "debug"]) {
        const original = console[level];
        console[level] = function (...args) {
            push({ k: "console", level, text: args.map((arg) => show(arg)).join(" ").slice(0, 20000), src: caller() });
            return original.apply(this, args);
        };
    }
    addEventListener("error", (event) => {
        if (event.message) {
            push({ k: "console", level: "error", text: event.message,
                   src: (event.filename || "") + (event.lineno ? ":" + event.lineno : "") });
        }
    }, true);
    addEventListener("unhandledrejection", (event) => {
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
    });
    try {
        performance.setResourceTimingBufferSize(5000);
        new PerformanceObserver((list) => list.getEntries().forEach((timing) => push(entry(timing))))
            .observe({ type: "resource", buffered: true });
    } catch (error) {}
    const page = () => {
        const navigation = performance.getEntriesByType("navigation")[0];
        if (navigation) push(entry(navigation));
    };
    if (document.readyState === "complete") page();
    else addEventListener("load", () => setTimeout(page, 0));

    // The method and status of what scripts ask for.
    const nativeFetch = window.fetch;
    if (nativeFetch) {
        window.fetch = function (input, init) {
            const url = String(input?.url || input);
            const method = String(init?.method || input?.method || "GET").toUpperCase();
            return nativeFetch.apply(this, arguments).then(
                (response) => {
                    push({ k: "req", url: response.url || url, method, status: response.status,
                           ctype: response.headers.get("content-type") || "" });
                    return response;
                },
                (error) => {
                    push({ k: "req", url, method, status: 0, error: String(error) });
                    throw error;
                },
            );
        };
    }
    const open = XMLHttpRequest.prototype.open;
    const send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (method, url) {
        this.__sail = { method: String(method).toUpperCase(), url: String(url) };
        return open.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function () {
        const request = this;
        request.addEventListener("loadend", () => {
            if (!request.__sail) return;
            let url = request.responseURL;
            try { url = url || new URL(request.__sail.url, location.href).href; } catch (error) {}
            push({ k: "req", url, method: request.__sail.method, status: request.status,
                   ctype: request.getResponseHeader("content-type") || "" });
        });
        return send.apply(this, arguments);
    };
})();
