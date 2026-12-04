  const officialHost = host => host === 'instagram.com' || host.endsWith('.instagram.com');
  const toUrl = value => {
    try { return new URL(value, location.href); } catch { return null; }
  };
  if (!demo && (location.protocol !== 'https:' || !officialHost(location.hostname))) return;

  const hiddenStyles = new WeakMap();
  function conceal(node, property, value, hidden) {
    if (!node?.style) return;
    if (hidden) {
      if (!hiddenStyles.has(node)) hiddenStyles.set(node, [
        node.style.getPropertyValue(property), node.style.getPropertyPriority(property)
      ]);
      node.style.setProperty(property, value, 'important');
    } else if (hiddenStyles.has(node)) {
      node.style.setProperty(property, ...hiddenStyles.get(node));
      hiddenStyles.delete(node);
    }
  }

  // Apply only matching rules to requests initiated by the website. No requests
  // are replayed, and no response bodies are read.
  if (privacy) {
    const filters = privacy.filters.map(pattern => new RegExp(pattern, 'i'));
    const sizes = 128 * 1024;
    const decoder = new TextDecoder();
    const bodyText = value => {
      if (typeof value === 'string') return value.slice(0, sizes);
      if (value instanceof URLSearchParams) return value.toString().slice(0, sizes);
      if (value instanceof FormData) {
        return Array.from(value.entries()).slice(0, 64).filter(([, v]) => typeof v === 'string')
          .map(([k, v]) => k + '=' + v.slice(0, 2048)).join('&');
      }
      if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) {
        const bytes = value instanceof ArrayBuffer ? new Uint8Array(value) :
          new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
        return decoder.decode(bytes.subarray(0, sizes));
      }
      return '';
    };
    function maySendReceipt(raw, body) {
      if (!receipt || !privacy.manual_mark_read || Date.now() > receipt.expires_ms ||
          threadId(location.href) !== receipt.thread) return false;
      const ids = new Set();
      const path = toUrl(raw)?.pathname || '';
      const rest = /\/direct_v2\/threads\/([a-z0-9_-]+)\/items\//i.exec(path);
      if (rest) ids.add(rest[1]);
      let text = String(body);
      try { text = decodeURIComponent(text); } catch {}
      text = text.replace(/\\+"/g, '"');
      for (const match of text.matchAll(/(?:^|[^a-z0-9_])(?:thread_id|thread_fbid|thread_key|threadId)["']?\s*[:=]\s*["']?([a-z0-9_-]+)(?![a-z0-9_-])/gi)) {
        ids.add(match[1]);
      }
      return ids.size === 1 && ids.has(receipt.thread);
    }
    const shouldBlock = (raw, body = '', friendlyName = '') => {
      const url = toUrl(raw);
      if (!url || url.protocol !== 'https:') return false;
      if (filters.some(rule => rule.test(url.href))) return true;
      if (!officialHost(url.hostname)) return false;
      const reason = classifyHttp(privacy, url.href, body, friendlyName);
      if (reason === 'ghost_direct' && maySendReceipt(url, body)) {
        return Boolean(classifyHttp({ ...privacy, ghost_direct: false }, url.href, body, friendlyName));
      }
      return Boolean(reason);

    };
    const safeResponse = () => new Response(JSON.stringify({
      status: 'ok', data: { xdt_api__v1__stories__reel__seen: { status: 'ok' } }
    }), { headers: { 'Content-Type': 'application/json' } });

    const fetchOriginal = window.fetch;
    window.fetch = async function(input, init) {
      const url = input instanceof Request ? input.url : input;
      const target = toUrl(url);
      if (target?.protocol === 'https:' && officialHost(target.hostname)) {
        let body = bodyText(init?.body);
        if (input instanceof Request && input.body && !init?.body &&
            /application\/(json|x-www-form-urlencoded)/i.test(input.headers.get('content-type') || '')) {
          try {
            const length = Number(input.headers.get('content-length'));
            if (!length || length <= sizes) {
              const reader = input.clone().body.getReader();
              const bytes = new Uint8Array(sizes);
              let used = 0;
              while (used < sizes) {
                const { done, value } = await reader.read();
                if (done) break;
                const available = Math.min(value.length, sizes - used);
                bytes.set(value.subarray(0, available), used);
                used += available;
              }
              if (used === sizes) void reader.cancel().catch(() => {});
              body = decoder.decode(bytes.subarray(0, used));
            }
          } catch { /* The original fetch handles unreadable or consumed streams. */ }
        }
        let friendly = input instanceof Request ? input.headers.get('x-fb-friendly-name') : '';
        try { friendly = new Headers(init?.headers).get('x-fb-friendly-name') || friendly; } catch {}
        if (shouldBlock(url, body, friendly)) return safeResponse();
      } else if (shouldBlock(url)) {
        return safeResponse();
      }
      return fetchOriginal.apply(this, arguments);
    };

    const xhr = new WeakMap();
    const open = XMLHttpRequest.prototype.open;
    const header = XMLHttpRequest.prototype.setRequestHeader;
    const send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(method, url) {
      const result = open.apply(this, arguments);
      xhr.set(this, { url, friendly: '' });
      return result;
    };
    XMLHttpRequest.prototype.setRequestHeader = function(name, value) {
      const result = header.apply(this, arguments);
      const info = xhr.get(this);
      if (info && String(name).toLowerCase() === 'x-fb-friendly-name') info.friendly = String(value);
      return result;
    };
    XMLHttpRequest.prototype.send = function(body) {
      const info = xhr.get(this);
      if (info && shouldBlock(info.url, bodyText(body), info.friendly)) {
        // Complete locally without contacting the server.
        open.call(this, 'GET', 'data:application/json,%7B%22status%22%3A%22ok%22%7D');
        return send.call(this);
      }
      return send.apply(this, arguments);
    };

    const beacon = window.navigator?.sendBeacon;
    if (beacon) navigator.sendBeacon = function(url, body) {
      if (shouldBlock(url, bodyText(body))) return true;
      return beacon.apply(this, arguments);
    };

    const socketSend = WebSocket.prototype.send;
    WebSocket.prototype.send = function(data) {
      const target = toUrl(this.url);
      if (target?.protocol === 'wss:' && officialHost(target.hostname)) {
        const text = bodyText(data);
        const reason = classifyWs(privacy, text);
        if (reason && (reason !== 'ghost_direct' || !maySendReceipt(target, text) ||
          classifyWs({ ...privacy, ghost_direct: false }, text))) return;
      }
      return socketSend.apply(this, arguments);
    };


  }

  const protectedChats = new Set(chats);
  function threadId(raw) {
    const url = toUrl(raw);
    if (!url || !officialHost(url.hostname)) return null;
    try {
      const path = decodeURIComponent(url.pathname).replaceAll('\\', '/');
      return /^\/direct\/t\/([a-z0-9_-]+)(?:\/|$)/i.exec(path)?.[1] || null;
    } catch { return null; }
  }
  function guardRoute() {
    const id = threadId(location.href);
    const blocked = protectedChats.has(id) && id !== allowedChat;
    const root = document.documentElement;
    conceal(root, 'visibility', 'hidden', blocked);
    if (blocked && id !== reportedChat) {
      reportedChat = id;
      window.ipc?.postMessage(token + ':chat:' + id);
    }
    if (!blocked) reportedChat = null;
  }
  let reportedChat;
  if (protectedChats.size) {
    for (const method of ['pushState', 'replaceState']) {
      const original = history[method];
      history[method] = function() {
        const result = original.apply(this, arguments);
        guardRoute();
        return result;
      };
    }
    addEventListener('popstate', guardRoute);
    addEventListener('click', event => {
      const id = threadId(event.target?.closest?.('a[href]')?.href);
      if (!protectedChats.has(id) || id === allowedChat) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      window.ipc?.postMessage(token + ':chat:' + id);
    }, true);
    guardRoute();
  }

  let previousHidden = new Set();
  function sweep() {
    guardRoute();
    const hidden = new Set();
    if (protectedChats.size) {
      for (const node of document.querySelectorAll('[data-thread-id], a[href*="/direct/t/"]')) {
        const id = node.getAttribute('data-thread-id') || threadId(node.href);
        if (protectedChats.has(id) && id !== allowedChat) {
          hidden.add(node.closest('[role="row"], [role="listitem"]') || node);
        }
      }
    }
    if (privacy) {
      if (privacy.selectors.length) {
        for (const node of document.querySelectorAll(privacy.selectors.join(','))) hidden.add(node);
      }
      const reels = /^\/reels?(\/|$)/.test(location.pathname);
      if (reels ? privacy.block_reels_ads : privacy.block_feed_ads || privacy.hide_sponsored_posts) {
        for (const card of document.querySelectorAll(reels ? 'main section, main article' : 'article')) {
          if (isSponsoredArticle(card)) hidden.add(card);
        }
      }
    }
    for (const node of previousHidden) {
      if (!hidden.has(node)) conceal(node, 'display', 'none', false);
    }
    for (const node of hidden) {
      conceal(node, 'display', 'none', true);
      for (const video of node.querySelectorAll('video')) video.pause();
    }
    previousHidden = hidden;
  }
  if (privacy || protectedChats.size) {
    const observer = new MutationObserver(protectedChats.size ? sweep : (() => {
      if (scheduled) return;
      scheduled = true;
      requestAnimationFrame(() => { scheduled = false; sweep(); });
    }));
    let scheduled;
    observer.observe(document, { childList: true, subtree: true, characterData: true });
    addEventListener('DOMContentLoaded', sweep, { once: true });
  }
