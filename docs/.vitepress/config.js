import { defineConfig } from 'vitepress'

export default defineConfig({
  title: 'Hotspots',
  description: 'Shows which files in a git repository to look at first.',
  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/logo.svg' }],

    // Open Graph
    ['meta', { property: 'og:type', content: 'website' }],
    ['meta', { property: 'og:site_name', content: 'Hotspots' }],
    ['meta', { property: 'og:image', content: 'https://docs.hotspots.dev/logo.svg' }],
    ['meta', { property: 'og:image:alt', content: 'Hotspots' }],

    // Twitter / X
    ['meta', { name: 'twitter:card', content: 'summary' }],
    ['meta', { name: 'twitter:image', content: 'https://docs.hotspots.dev/logo.svg' }],
  ],

  themeConfig: {
    logo: '/logo.svg',
    // hotspots.dev's own wordmark is lowercase (Header.astro: "hotspots") — match it
    // exactly rather than defaulting to the capitalized `title` above.
    siteTitle: 'hotspots',

    nav: [
      { text: 'hotspots.dev', link: 'https://hotspots.dev' }
    ],

    socialLinks: [
      { icon: 'github', link: 'https://github.com/Stephen-Collins-tech/hotspots' }
    ],

    footer: {
      message: 'Released under the MIT License. · <a href="https://hotspots.dev">hotspots.dev</a>',
      copyright: 'Copyright © 2026 Stephen Collins'
    },

    search: {
      provider: 'local'
    },

    editLink: {
      pattern: 'https://github.com/Stephen-Collins-tech/hotspots/edit/main/README.md',
      text: 'Edit this page on GitHub'
    },
  },

  // The site is the README; CONTRIBUTING.md is read on GitHub.
  srcExclude: ['CONTRIBUTING.md'],

  // The README links to files outside the site.
  ignoreDeadLinks: [/LICENSE-MIT/]
})
