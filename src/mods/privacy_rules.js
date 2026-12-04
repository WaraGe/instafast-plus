  function classifyHttp(c, url, bodyStr, friendlyName) {
    const u = String(url || "").toLowerCase();
    const b = String(bodyStr || "").toLowerCase();
    const f = String(friendlyName || "").toLowerCase();
    const bf = f ? (b + " " + f) : b;

    // Ghost Story (legacy REST + modern GraphQL PolarisStoriesV3SeenMutation / viewSeenAt)
    if (
      c.ghost_story &&
      (u.indexOf("/stories/reel/seen") !== -1 ||
        u.indexOf("/media/seen") !== -1 ||
        u.indexOf("reel_seen") !== -1 ||
        u.indexOf("/stories/seen") !== -1 ||
        bf.indexOf("polarismarkstoryseen") !== -1 ||
        bf.indexOf("viewseenmutation") !== -1 ||
        bf.indexOf("storiesv3seenmutation") !== -1 ||
        bf.indexOf("storiesupdateseenstatemutation") !== -1 ||
        bf.indexOf("storyseenmutation") !== -1 ||
        bf.indexOf("reelseenmutation") !== -1 ||
        bf.indexOf("stories__reel__seen") !== -1 ||
        bf.indexOf("view_seen_at") !== -1 ||
        bf.indexOf("viewseenat") !== -1 ||
        (bf.indexOf("reelmediaid") !== -1 && bf.indexOf("seen") !== -1))
    ) {
      return "ghost_story";
    }

    // Ghost Live
    if (
      c.ghost_live &&
      (u.indexOf("/live/") !== -1 &&
        (u.indexOf("/heartbeat") !== -1 || u.indexOf("/enter") !== -1 || u.indexOf("/join") !== -1))
    ) {
      return "ghost_live";
    }

    // Ghost Direct read receipts (REST + GraphQL + LightSpeed)
    if (
      c.ghost_direct &&
      ((u.indexOf("/direct_v2/") !== -1 && u.indexOf("/seen") !== -1) ||
        u.indexOf("mark_seen") !== -1 ||
        u.indexOf("mark_read") !== -1 ||
        u.indexOf("mark_as_read") !== -1 ||
        bf.indexOf("mark_seen") !== -1 ||
        bf.indexOf("direct_mark_seen") !== -1 ||
        bf.indexOf("mark_thread_seen") !== -1 ||
        bf.indexOf("markthreadread") !== -1 ||
        bf.indexOf("markthreadasread") !== -1 ||
        bf.indexOf("mark_as_read") !== -1 ||
        bf.indexOf("mark_read") !== -1 ||
        bf.indexOf("ig_mark_thread_read") !== -1 ||
        bf.indexOf("last_read_watermark") !== -1 ||
        bf.indexOf("watermark_timestamp") !== -1 ||
        bf.indexOf("read_watermark") !== -1 ||
        bf.indexOf("read_receipt") !== -1 ||
        bf.indexOf("send_read_receipt") !== -1 ||
        bf.indexOf("update_read_receipt") !== -1 ||
        bf.indexOf("polarisdirectmarkthreadseen") !== -1 ||
        bf.indexOf("igdmarkthreadread") !== -1 ||
        bf.indexOf("igdmarkthreadasread") !== -1 ||
        (bf.indexOf("seen_state") !== -1 &&
          (bf.indexOf("thread") !== -1 || bf.indexOf("direct") !== -1 || bf.indexOf("igd") !== -1)))
    ) {
      return "ghost_direct";
    }

    // Anti-Typing
    if (
      c.anti_typing &&
      (u.indexOf("/broadcast/typing") !== -1 ||
        u.indexOf("typing_indicator") !== -1 ||
        bf.indexOf("indicate_activity") !== -1 ||
        bf.indexOf("thread_typing") !== -1 ||
        bf.indexOf("send_typing") !== -1)
    ) {
      return "anti_typing";
    }

    // Hide Online Status & Hide Last Activity
    if (
      (c.hide_online_status || c.hide_last_activity) &&
      (u.indexOf("/presence/") !== -1 ||
        u.indexOf("get_presence") !== -1 ||
        u.indexOf("set_presence") !== -1 ||
        u.indexOf("activity_status") !== -1 ||
        bf.indexOf("last_activity") !== -1)
    ) {
      return "hide_presence";
    }

    // Ad / Telemetry endpoints
    if (
      (c.block_feed_ads || c.block_story_ads || c.block_reels_ads || c.block_shopping_ads || c.hide_sponsored_posts) &&
      (u.indexOf("logging_client_events") !== -1 ||
        u.indexOf("/ad_impression") !== -1 ||
        u.indexOf("/ads/pixel") !== -1 ||
        u.indexOf("/api/v1/ads/") !== -1)
    ) {
      return "ad_telemetry";
    }

    return null;
  }


  function classifyWs(c, text) {
    if (!text) return null;
    const lower = text.toLowerCase();
    if (
      c.ghost_direct &&
      (lower.indexOf("mark_seen") !== -1 ||
        lower.indexOf("mark_thread_seen") !== -1 ||
        lower.indexOf("read_receipt") !== -1 ||
        lower.indexOf("last_read_watermark") !== -1 ||
        lower.indexOf("watermark_timestamp") !== -1 ||
        lower.indexOf("read_watermark") !== -1 ||
        lower.indexOf("markthreadread") !== -1 ||
        lower.indexOf("markthreadasread") !== -1 ||
        lower.indexOf("mark_as_read") !== -1 ||
        lower.indexOf("mark_read") !== -1 ||
        lower.indexOf("ig_mark_thread_read") !== -1 ||
        lower.indexOf("update_read_receipt") !== -1 ||
        lower.indexOf("seen_timestamp") !== -1 ||
        (lower.indexOf("/ls_req") !== -1 &&
          (lower.indexOf('"label":"21"') !== -1 ||
            lower.indexOf('\\"label\\":\\"21\\"') !== -1 ||
            lower.indexOf('"label":21') !== -1 ||
            lower.indexOf('\\"label\\":21') !== -1)))
    ) {
      return "ghost_direct";
    }
    if (
      c.anti_typing &&
      (lower.indexOf("indicate_activity") !== -1 ||
        lower.indexOf("typing_indicator") !== -1 ||
        lower.indexOf("thread_typing") !== -1 ||
        lower.indexOf("send_typing") !== -1 ||
        lower.indexOf('"is_typing":true') !== -1 ||
        lower.indexOf('\\"is_typing\\":true') !== -1 ||
        lower.indexOf('"is_typing":1') !== -1 ||
        lower.indexOf('\\"is_typing\\":1') !== -1)
    ) {
      return "anti_typing";
    }
    if (
      (c.hide_online_status || c.hide_last_activity) &&
      (lower.indexOf("presence_update") !== -1 ||
        lower.indexOf("set_presence") !== -1 ||
        lower.indexOf("activity_status") !== -1 ||
        lower.indexOf("last_activity") !== -1 ||
        lower.indexOf("/ls_foreground_state") !== -1)
    ) {
      return "hide_presence";
    }
    return null;
  }
