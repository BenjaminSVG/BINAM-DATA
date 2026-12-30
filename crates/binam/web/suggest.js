"use strict";
/* Binam Data suggestions: the one autocomplete + signature-help popup of every formula editor (DAX and M).
   AC.attach(textarea, provider) works on a plain <textarea>; the provider only knows its language:
     provider.context(text, caret, force) -> null | { from, items, soft }
        items: { l: label, k: kind, d: description, ins: text, from?, to?, tip?, more? } already filtered and ordered
        soft:  the list shows, but nothing is preselected (Enter / Tab keep their normal meaning until an arrow is pressed)
     provider.signature(text, caret) -> null | Node[]
     provider.off() -> true when the user has disabled it
   provider.cls adds per-language class names. */
const AC = (() => {
  const fold = (s) => s.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
  /* 0 exact, 1 prefix, 2 word start, 3 inside, -1 no match */
  const score = (label, q) => {
    if (!q) return 1;
    const l = fold(label), i = l.indexOf(q);
    if (i < 0) return -1;
    if (i === 0) return l.length === q.length ? 0 : 1;
    for (let j = i; j >= 0; j = l.indexOf(q, j + 1)) if (/[^a-z0-9]/.test(l[j - 1])) return 2;
    return q.length > 1 ? 3 : -1;
  };
  /* items come in order of preference, kept inside each score; m = names to match (default: the label), sc = score already known */
  const rank = (items, q) => {
    const f = fold(q), out = [[], [], [], []];
    for (const it of items) { const n = (it.m || [it.l]).map((x) => score(x, f)).filter((x) => x >= 0), s = it.sc ?? (n.length ? Math.min(...n) : -1); if (s >= 0) out[s].push(it); }
    return out.flat();
  };
  /* replace [a, b) as if typed, so Ctrl+Z works (setRangeText and .value wipe the undo history) */
  const replace = (ta, a, b, text) => {
    if (document.activeElement !== ta) ta.focus();
    ta.setSelectionRange(a, b);
    if (a === b && !text) return;
    let ok = false;
    try { ok = document.execCommand(text ? "insertText" : "delete", false, text); } catch { /* not available */ }
    if (!ok) { ta.setRangeText(text, a, b, "end"); ta.dispatchEvent(new Event("input", { bubbles: true })); }
  };
  /* caret position in viewport coordinates, measured on a copy of the text (soft wrap, tabs and wide characters included) */
  const COPY = ["fontFamily", "fontSize", "fontWeight", "fontStyle", "fontVariantLigatures", "letterSpacing", "lineHeight", "tabSize", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft", "wordBreak", "overflowWrap", "textIndent"];
  const caretBox = (ta, pos) => {
    const cs = getComputedStyle(ta), R = ta.getBoundingClientRect(), m = document.createElement("div"), mark = document.createElement("span");
    for (const p of COPY) m.style[p] = cs[p];
    const soft = ta.getAttribute("wrap") !== "off" && !/^(pre|nowrap)$/.test(cs.whiteSpace);
    Object.assign(m.style, { position: "fixed", left: "0", top: "0", visibility: "hidden", border: "0", boxSizing: "border-box", whiteSpace: soft ? "pre-wrap" : "pre", width: soft ? ta.clientWidth + "px" : "max-content" });
    mark.textContent = "\u200b";
    m.append(ta.value.slice(0, pos), mark, soft ? ta.value.slice(pos).split(/\s/)[0] : "");
    document.body.append(m);
    const M = m.getBoundingClientRect(), K = mark.getBoundingClientRect();
    const lh = parseFloat(cs.lineHeight) || K.height * 1.2, mid = K.top - M.top + K.height / 2;
    m.remove();
    const x = R.left + ta.clientLeft + K.left - M.left - ta.scrollLeft, top = R.top + ta.clientTop + mid - lh / 2 - ta.scrollTop;
    return { x, top, bottom: top + lh, R };
  };
  let uid = 0, live = null; /* live: closes the popups on screen */
  document.addEventListener("binam:view", () => live && live());
  function attach(ta, P) {
    const cls = P.cls || {}, id = "ac" + ++uid;
    const ac = h("div", { class: "dx-ac" + (cls.ac ? " " + cls.ac : ""), id, role: "listbox", "aria-label": tr("Sugerencias"), hidden: true });
    const sig = h("div", { class: "dx-sig" + (cls.sig ? " " + cls.sig : ""), hidden: true });
    ta.setAttribute("aria-autocomplete", "list"); ta.setAttribute("aria-controls", id); ta.setAttribute("autocomplete", "off");
    let items = [], sel = -1, ctx = null, at = -1, seen = -1, own = false;
    const mount = () => { if (!ac.isConnected || ac.parentElement !== (P.host || ta.parentElement)) (P.host || ta.parentElement).append(ac, sig); };
    const off = () => !!(P.off && P.off());
    const hide = () => { ac.hidden = true; items = []; ctx = null; sel = -1; ta.removeAttribute("aria-activedescendant"); };
    /* long lists are drawn in pieces */
    const draw = (upto) => {
      while (ac.children.length < Math.min(upto, items.length)) {
        const i = ac.children.length, it = items[i];
        ac.append(h("div", { class: "dx-it" + (cls.it ? " " + cls.it : ""), id: id + "-" + i, role: "option", "aria-selected": "false", title: it.tip || it.d || "", onmousedown: (e) => { e.preventDefault(); if (e.button === 0) accept(i); } },
          h("span", { class: "dx-ic " + it.k }, ico({ fn: "fx", tbl: "table", col: "abc", meas: "sigma", kw: "kw", var: "abc", const: "pi" }[it.k] || "chevR", 13)), h("span", { class: "dx-l l" }, it.l), h("span", { class: "dx-d" }, it.d || "")));
      }
    };
    const select = (i) => {
      const old = ac.children[sel]; if (old) { old.classList.remove("on"); old.setAttribute("aria-selected", "false"); }
      sel = i; if (i < 0) return;
      draw(i + 40);
      const el = ac.children[i]; el.classList.add("on"); el.setAttribute("aria-selected", "true"); ta.setAttribute("aria-activedescendant", el.id);
      if (el.offsetTop < ac.scrollTop) ac.scrollTop = el.offsetTop; else if (el.offsetTop + el.offsetHeight > ac.scrollTop + ac.clientHeight) ac.scrollTop = el.offsetTop + el.offsetHeight - ac.clientHeight;
    };
    const put = (el, x, y) => {
      el.style.left = x + "px"; el.style.top = y + "px";
      const r = el.getBoundingClientRect(); /* an ancestor with a transform moves the origin of fixed boxes */
      if (Math.abs(r.left - x) > 1 || Math.abs(r.top - y) > 1) { el.style.left = 2 * x - r.left + "px"; el.style.top = 2 * y - r.top + "px"; }
    };
    function place() {
      if (ac.hidden && sig.hidden) return;
      const c = caretBox(ta, ta.selectionStart), W = innerWidth, H = innerHeight, G = 4;
      /* the caret line has scrolled out of the editor: nothing to point at */
      if (c.bottom < c.R.top - 1 || c.top > c.R.bottom + 1) { hide(); sig.hidden = true; return; }
      const X = (el) => Math.max(G, Math.min(c.x, W - el.offsetWidth - G)); let L = null;
      if (!ac.hidden) {
        ac.style.maxHeight = "";
        const below = H - G - c.bottom - 2, above = c.top - 2 - G, up = ac.offsetHeight > below && above > below;
        ac.style.maxHeight = Math.max(48, Math.min(220, up ? above : below)) + "px";
        put(ac, X(ac), up ? c.top - 2 - ac.offsetHeight : c.bottom + 2);
        L = ac.getBoundingClientRect();
      }
      if (!sig.hidden) {
        const s = sig.offsetHeight, up = L && L.top < c.top;
        /* above the line when it fits inside the editor; if not below it, past the list; then above everything */
        const spots = [c.top - s - 4 >= c.R.top && !up ? c.top - s - 4 : -1, L && !up ? L.bottom + 2 : c.bottom + 2, up ? L.top - s - 2 : c.top - s - 4];
        put(sig, X(sig), spots.find((y) => y >= G && y + s <= H - G) ?? Math.max(G, H - G - s));
      }
    }
    function complete(o = {}) {
      const p = ta.selectionStart;
      if (off() || p !== ta.selectionEnd || ta.disabled || ta.readOnly) return hide();
      const c = P.context(ta.value, p, !!o.force);
      if (!c || !c.items.length || (o.bulk && c.soft)) return hide();
      live = () => { hide(); sig.hidden = true; };
      ctx = c; items = c.items; at = p; sel = -1;
      mount(); ac.replaceChildren(); ac.scrollTop = 0; draw(60); ac.hidden = false;
      if (o.force || !(c.soft || o.soft)) select(0);
    }
    function signature() {
      const s = off() || document.activeElement !== ta ? null : P.signature(ta.value, ta.selectionStart);
      sig.hidden = !s; if (s) { live = () => { hide(); sig.hidden = true; }; mount(); sig.replaceChildren(...s); }
    }
    const span = (it) => [it.from ?? ctx.from, it.to ?? at];
    function accept(i) {
      const it = items[i]; if (!it) return;
      const [a, b] = span(it);
      hide(); own = true; replace(ta, a, b, it.ins); own = false;
      /* a call or a keyword asks for more: the input event has already offered what comes next. A finished name does not */
      if (!it.more) hide();
      signature(); place();
    }
    /* accepting would leave the text as it is */
    const idle = (it) => { const [a, b] = span(it); return b === at && ta.value.slice(a, b).toLowerCase() === it.ins.trim().toLowerCase(); };
    ta.addEventListener("input", (e) => {
      seen = ta.selectionStart;
      if (e.isComposing) return;
      /* text that arrives in one go (paste, undo, a script) preselects nothing, and with no word at the caret it opens nothing */
      const bulk = !own && (!/^(insertText|insertLineBreak|insertCompositionText|delete)/.test(e.inputType || "") || (e.data || "").length > 2);
      complete({ soft: bulk, bulk }); signature(); place();
    });
    ta.addEventListener("compositionend", () => { complete(); signature(); place(); });
    ta.addEventListener("keydown", (e) => {
      if (e.isComposing) return;
      const eat = () => { e.preventDefault(); e.stopImmediatePropagation(); };
      if (e.key === " " && e.ctrlKey) { eat(); complete({ force: true }); signature(); place(); return; }
      if (ac.hidden) { if (e.key === "Escape" && !sig.hidden && P.escSig) { eat(); sig.hidden = true; } return; }
      const n = items.length, plain = !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey;
      if (e.key === "Escape") { eat(); hide(); place(); return; }
      if (!plain) return;
      if (e.key === "ArrowDown") { eat(); select((sel + 1) % n); } else if (e.key === "ArrowUp") { eat(); select(sel <= 0 ? n - 1 : sel - 1); }
      else if (e.key === "PageDown") { eat(); select(Math.min(n - 1, Math.max(0, sel) + 10)); } else if (e.key === "PageUp") { eat(); select(Math.max(0, sel - 10)); }
      else if (e.key === "Enter" || e.key === "Tab") { if (sel < 0 || idle(items[sel])) { hide(); return; } eat(); accept(sel); }
    }, true);
    /* the caret moved without typing: keep the list only while it is still on the same word */
    const moved = () => {
      if (!ta.isConnected) { document.removeEventListener("selectionchange", moved); return; }
      if (document.activeElement !== ta || ta.selectionEnd === seen) return;
      seen = ta.selectionEnd;
      if (!ac.hidden && ta.selectionStart !== at) { const from = ctx.from; complete(); if (ctx && (ctx.from !== from || ctx.soft)) hide(); }
      signature(); place();
    };
    ta.addEventListener("focus", () => document.addEventListener("selectionchange", moved));
    ta.addEventListener("click", () => { hide(); signature(); place(); });
    ta.addEventListener("blur", () => { hide(); sig.hidden = true; document.removeEventListener("selectionchange", moved); });
    ta.addEventListener("scroll", place);
    ac.addEventListener("mousedown", (e) => e.preventDefault()); /* dragging the scrollbar must not take the focus away */
    ac.addEventListener("scroll", () => { if (ac.scrollTop + ac.clientHeight > ac.scrollHeight - 80) draw(ac.children.length + 60); });
    const track = (e) => { if (!ta.isConnected) { removeEventListener("scroll", track, true); removeEventListener("resize", track); } else if (e.target !== ac && e.target !== ta) place(); };
    addEventListener("scroll", track, true); addEventListener("resize", track);
    return { ac, sig, complete, signature, place, hide };
  }
  return { attach, replace, rank, fold };
})();
