// @ts-check

/** @type {import('@docusaurus/types').Config} */
const config = {
  title: 'STM32-Emu',
  tagline: 'Real Cortex-M4 firmware on an emulated MCU — Rust CPU + Rust peripherals, all WebAssembly',
  favicon: 'img/favicon.svg',

  url: 'https://danish9661.github.io',
  baseUrl: '/stm32-emu/',

  organizationName: 'danish9661',
  projectName: 'stm32-emu',
  deploymentBranch: 'gh-pages',
  trailingSlash: false,

  onBrokenLinks: 'warn',
  onBrokenMarkdownLinks: 'warn',

  i18n: {
    defaultLocale: 'en',
    locales: ['en'],
  },

  presets: [
    [
      'classic',
      /** @type {import('@docusaurus/preset-classic').Options} */
      ({
        docs: {
          sidebarPath: './sidebars.js',
          editUrl: 'https://github.com/danish9661/stm32-emu/tree/master/website/',
        },
        blog: false,
        theme: {
          customCss: './src/css/custom.css',
        },
      }),
    ],
  ],

  themeConfig:
    /** @type {import('@docusaurus/preset-classic').ThemeConfig} */
    ({
      image: 'img/social-card.png',
      navbar: {
        title: 'STM32-Emu',
        logo: {
          alt: 'STM32F4 Logo',
          src: 'img/logo.svg',
        },
        items: [
          {
            type: 'docSidebar',
            sidebarId: 'docsSidebar',
            position: 'left',
            label: 'Documentation',
          },
          {
            href: '/stm32-emu/console.html',
            label: 'Live Demo',
            position: 'left',
          },
          {
            href: 'https://github.com/danish9661/stm32-emu',
            label: 'GitHub',
            position: 'right',
          },
          {
            href: 'https://www.npmjs.com/package/stm32-emu',
            label: 'npm',
            position: 'right',
          },
        ],
      },
      footer: {
        style: 'dark',
        links: [
          {
            title: 'Docs',
            items: [
              { label: 'Architecture', to: '/docs/architecture' },
              { label: 'Usage', to: '/docs/usage' },
              { label: 'Peripherals', to: '/docs/peripherals' },
              { label: 'Components', to: '/docs/components' },
            ],
          },
          {
            title: 'Community',
            items: [
              { label: 'GitHub', href: 'https://github.com/danish9661/stm32-emu' },
              { label: 'npm', href: 'https://www.npmjs.com/package/stm32-emu' },
            ],
          },
          {
            title: 'More',
            items: [
              { label: 'Live Demo', href: '/stm32-emu/console.html' },
              { label: 'DOOM', href: '/stm32-emu/doom.html' },
            ],
          },
        ],
        copyright: `Copyright ${new Date().getFullYear()} Danish. Built with Docusaurus.`,
      },
      prism: {
        theme: require('prism-react-renderer').themes.github,
        darkTheme: require('prism-react-renderer').themes.dracula,
        additionalLanguages: ['bash', 'rust', 'toml', 'yaml', 'json', 'c'],
      },
      colorMode: {
        defaultMode: 'dark',
        disableSwitch: false,
        respectPrefersColorScheme: true,
      },
    }),
};

module.exports = config;
