export default defineAppConfig({
  // The words of the layout itself (search, "on this page", previous and next) come from Docus,
  // in the language of the page.
  seo: {
    title: 'Ntfy Shuo',
    description: 'A desktop client for ntfy on macOS and Windows.'
  },
  header: {
    title: 'Ntfy Shuo'
  },
  // "Edit this page" and "report an issue" lead to the repository.
  github: {
    url: 'https://github.com/k90325248/ntfy-shuo',
    branch: 'main',
    rootDir: 'site'
  },
  ui: {
    // The app's blue (`brand` is defined in app.css, as in the app's own main.css).
    colors: { primary: 'brand', neutral: 'slate' }
  }
});
