// Sail: the parts of Chrome's extension API that WebKit does not have,
// added before an extension's own code runs, so an extension made for
// Chrome does not stop at the first call that is missing. Only what the
// extension asks for in its manifest, and only what WebKit lacks.
(() => {
    "use strict";
    const namespaces = [...new Set([globalThis.chrome, globalThis.browser])].filter((namespace) => namespace && typeof namespace === "object");
    if (!namespaces.length) return;
    let manifest = {};
    try {
        manifest = namespaces[0].runtime.getManifest() || {};
    } catch {}
    const asked = new Set([...(manifest.permissions || []), ...(manifest.optional_permissions || [])]);

    // An event: listeners kept, never called, as Sail never sends it.
    const makeEvent = () => {
        const listeners = new Set();
        return {
            addListener: (listener) => void listeners.add(listener),
            removeListener: (listener) => void listeners.delete(listener),
            hasListener: (listener) => listeners.has(listener),
            hasListeners: () => listeners.size > 0,
        };
    };

    // Chrome's functions take a callback or give a promise.
    const reply = (value, callback) => {
        if (typeof callback === "function") {
            queueMicrotask(() => callback(value));
            return undefined;
        }
        return Promise.resolve(value);
    };

    const added = {};

    // chrome.privacy: Sail saves no passwords and fills no forms of its own,
    // so there is nothing for an extension to turn off; each setting reads
    // as fixed.
    const setting = (value) => ({
        get: (details, callback) => reply({ value, levelOfControl: "not_controllable" }, typeof details === "function" ? details : callback),
        set: (details, callback) => reply(undefined, callback),
        clear: (details, callback) => reply(undefined, callback),
        onChange: makeEvent(),
    });
    const settings = (values) => Object.fromEntries(Object.entries(values).map(([name, value]) => [name, setting(value)]));
    added.privacy = {
        network: settings({ networkPredictionEnabled: false, webRTCIPHandlingPolicy: "default" }),
        services: settings({
            alternateErrorPagesEnabled: false,
            autofillAddressEnabled: false,
            autofillCreditCardEnabled: false,
            autofillEnabled: false,
            passwordSavingEnabled: false,
            safeBrowsingEnabled: true,
            safeBrowsingExtendedReportingEnabled: false,
            searchSuggestEnabled: true,
            spellingServiceEnabled: false,
            translationServiceEnabled: false,
        }),
        websites: settings({
            adMeasurementEnabled: false,
            doNotTrackEnabled: false,
            fledgeEnabled: false,
            hyperlinkAuditingEnabled: false,
            protectedContentEnabled: true,
            referrersEnabled: true,
            relatedWebsiteSetsEnabled: false,
            thirdPartyCookiesAllowed: false,
            topicsEnabled: false,
        }),
        IPHandlingPolicy: {
            DEFAULT: "default",
            DEFAULT_PUBLIC_AND_PRIVATE_INTERFACES: "default_public_and_private_interfaces",
            DEFAULT_PUBLIC_INTERFACE_ONLY: "default_public_interface_only",
            DISABLE_NON_PROXIED_UDP: "disable_non_proxied_udp",
        },
    };

    // chrome.declarativeContent: rules that show the extension's button on
    // some pages. Sail shows the button on every page, so a rule that would
    // show it just turns it on.
    const declarative = (instanceType) =>
        class {
            constructor(options) {
                Object.assign(this, options || {});
                this.instanceType = instanceType;
            }
        };
    const ShowAction = declarative("declarativeContent.ShowAction");
    const rules = new Map();
    let nextRule = 1;
    const onPageChanged = makeEvent();
    onPageChanged.addRules = (list, callback) => {
        const kept = (list || []).map((rule) => ({ ...rule, id: rule.id || `sail-${nextRule++}`, priority: rule.priority ?? 100 }));
        kept.forEach((rule) => rules.set(rule.id, rule));
        if (kept.some((rule) => (rule.actions || []).some((action) => action instanceof ShowAction))) {
            for (const namespace of namespaces) {
                try {
                    Promise.resolve((namespace.action || namespace.browserAction)?.enable?.()).catch(() => {});
                } catch {}
            }
        }
        return reply(kept, callback);
    };
    onPageChanged.removeRules = (ids, callback) => {
        if (typeof ids === "function") [ids, callback] = [undefined, ids];
        if (ids == null) rules.clear();
        else ids.forEach((id) => rules.delete(id));
        return reply(undefined, callback);
    };
    onPageChanged.getRules = (ids, callback) => {
        if (typeof ids === "function") [ids, callback] = [undefined, ids];
        const all = [...rules.values()];
        return reply(ids == null ? all : all.filter((rule) => ids.includes(rule.id)), callback);
    };
    added.declarativeContent = {
        onPageChanged,
        PageStateMatcher: declarative("declarativeContent.PageStateMatcher"),
        ShowAction,
        ShowPageAction: ShowAction,
        SetIcon: declarative("declarativeContent.SetIcon"),
        RequestContentScript: declarative("declarativeContent.RequestContentScript"),
    };

    // Events WebKit does not send, on namespaces it has: an extension that
    // listens to them hears nothing, instead of stopping at that line.
    const events = {
        action: ["onUserSettingsChanged"],
        runtime: ["onRestartRequired", "onSuspend", "onSuspendCanceled", "onUpdateAvailable"],
        tabs: ["onReplaced", "onZoomChange"],
        webNavigation: ["onCreatedNavigationTarget", "onHistoryStateUpdated", "onReferenceFragmentUpdated", "onTabReplaced"],
        windows: ["onBoundsChanged"],
    };
    for (const namespace of namespaces) {
        for (const [name, names] of Object.entries(events)) {
            const part = namespace[name];
            if (!part || typeof part !== "object") continue;
            for (const event of names) {
                if (part[event] !== undefined) continue;
                try {
                    Object.defineProperty(part, event, { value: makeEvent(), configurable: true, enumerable: true, writable: true });
                } catch {}
            }
        }
    }

    for (const namespace of namespaces) {
        const missing = Object.keys(added).filter((name) => asked.has(name) && namespace[name] === undefined);
        if (!missing.length) continue;
        for (const name of missing) {
            try {
                Object.defineProperty(namespace, name, { value: added[name], configurable: true, enumerable: true, writable: true });
            } catch {}
        }
        if (missing.every((name) => namespace[name] === added[name])) continue;
        // A namespace that takes no new properties: a stand-in that has them.
        const standIn = new Proxy(namespace, {
            get: (target, name) => (missing.includes(name) ? added[name] : target[name]),
            has: (target, name) => missing.includes(name) || name in target,
        });
        for (const global of ["chrome", "browser"]) {
            if (globalThis[global] !== namespace) continue;
            try {
                Object.defineProperty(globalThis, global, { value: standIn, configurable: true, enumerable: true, writable: true });
            } catch {}
        }
    }
})();
