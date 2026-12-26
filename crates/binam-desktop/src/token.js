// Session token of the desktop window: sent as a header to this exact origin (host and port) only. A cookie would also travel to any
// other service listening on another port of 127.0.0.1, so the window does not use one (docs/notes/73, finding 6).
((origin, token) => {
  if (location.origin !== origin) return;
  const send = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const url = new URL(input instanceof Request ? input.url : input, location.href);
    if (url.origin !== origin || !url.pathname.startsWith("/api/")) return send(input, init);
    const headers = new Headers((init && init.headers) || (input instanceof Request ? input.headers : undefined));
    headers.set("X-Binam-Token", token);
    return send(input, { ...init, headers, redirect: "error" });
  };
})
