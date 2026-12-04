// Cloudflare runs this only for an address that is not a file of the site: a folder, such as
// /rust/ or /rust/docs/, and an address that doesn't exist. Every file is served as it is, with
// the address the pages, the sitemap and the canonical links give it. See wrangler.toml.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const index = (path) => env.ASSETS.fetch(new Request(new URL(path + 'index.html', url), request));

    if (url.pathname.endsWith('/')) {
      const page = await index(url.pathname);
      if (page.status !== 404) return page;
    } else if ((await index(url.pathname + '/')).status !== 404) {
      // A folder asked for without its last slash: the pages' relative links need it.
      return Response.redirect(url.origin + url.pathname + '/' + url.search, 301);
    }

    if (!url.pathname.endsWith('/')) {
      // A page asked for without its ".html".
      const file = new URL(url.pathname + '.html' + url.search, url);
      if ((await env.ASSETS.fetch(new Request(file, { method: 'HEAD' }))).status !== 404) return Response.redirect(file, 301);
    }

    return new Response('Not found. The site starts at ' + url.origin + '/rust/\n', {
      status: 404,
      headers: { 'content-type': 'text/plain; charset=utf-8', 'x-robots-tag': 'noindex' },
    });
  },
};
