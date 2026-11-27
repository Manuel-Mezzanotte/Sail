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
    // The page's tree is whole: the elements can be read.
    if (document.readyState === "loading") {
        addEventListener("DOMContentLoaded", () => push({ k: "ready" }));
    } else {
        push({ k: "ready" });
    }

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
        removeEventListener("mouseover", over, true);
        removeEventListener("click", chosen, true);
        removeEventListener("keydown", escape, true);
        mark(null);
    };

    const hidden = (name, value) => Object.defineProperty(window, name, { value, enumerable: false });
    hidden("__sailDomRoot", () => JSON.stringify(summary(document.documentElement, 0)));
    hidden("__sailDomChildren", (path) => {
        const node = at(path);
        return JSON.stringify(node ? kids(node).slice(0, 1000).map(summary) : []);
    });
    hidden("__sailDomMark", (path) => { mark(path ? at(path) : null); return ""; });
    hidden("__sailDomPick", (on) => {
        if (on && !picking) {
            picking = true;
            addEventListener("mouseover", over, true);
            addEventListener("click", chosen, true);
            addEventListener("keydown", escape, true);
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
})();
