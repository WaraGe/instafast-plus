  const SPONSORED_LABEL_RE = /^(?:patrocinado|sponsored|publicidade|an[úu]ncio)$/i;

  function isSponsoredArticle(art) {
    if (!art || art.nodeType !== 1) return false;
    if (art.getAttribute("data-ad-feed-item") === "true" || art.getAttribute("data-if-ad-kind") === "sponsored" || art.getAttribute("data-if-ad-kind") === "feed") {
      return true;
    }
    if (art.querySelector && art.querySelector('[aria-label="Patrocinado"], [aria-label="Sponsored"], a[href*="l.instagram.com"][href*="ad_id="]')) {
      return true;
    }
    // Check leaf labels in header (or first 35 spans/links if no <header>) so captions/comments never trigger false positives
    const header = art.querySelector ? art.querySelector("header") : null;
    const scope = header || art;
    const nodes = scope.querySelectorAll ? scope.querySelectorAll("span, a") : [];
    const limit = Math.min(nodes.length, header ? 40 : 35);
    for (let i = 0; i < limit; i++) {
      const el = nodes[i];
      if (!el || el.children.length > 0) continue;
      if (el.closest && el.closest("[data-if-injected]")) continue;
      const txt = String(el.textContent || "").replace(/[\u200B-\u200D\uFEFF]/g, "").trim();
      if (txt && txt.length <= 24 && SPONSORED_LABEL_RE.test(txt)) {
        return true;
      }
    }
    return false;
  }

