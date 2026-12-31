import { defineConfig } from 'vitepress'

// GitHub Pages serves project sites from a sub-path; CI passes it in.
const base = `${process.env.BASE_PATH ?? ''}/`

const localeRedirectScript = `(() => {
  const base = ${JSON.stringify(base)};
  const storageKey = 'rummo-wiki-locale';
  const normalizedBase = base.endsWith('/') ? base : base + '/';
  const bareBase = normalizedBase.length > 1 ? normalizedBase.slice(0, -1) : '/';
  const path = window.location.pathname;
  const isRoot = path === normalizedBase || path === bareBase || path === normalizedBase + 'index.html';
  if (!isRoot) return;

  let saved = null;
  try {
    saved = window.localStorage.getItem(storageKey);
  } catch {}

  if (!saved && document.referrer) {
    try {
      const ref = new URL(document.referrer);
      if (
        ref.origin === window.location.origin &&
        (ref.pathname === normalizedBase + 'zh' || ref.pathname.startsWith(normalizedBase + 'zh/'))
      ) {
        saved = 'en';
        try {
          window.localStorage.setItem(storageKey, 'en');
        } catch {}
      }
    } catch {}
  }

  let target = saved === 'zh' || saved === 'en' ? saved : null;
  if (!target) {
    const langs =
      Array.isArray(navigator.languages) && navigator.languages.length
        ? navigator.languages
        : [navigator.language || ''];
    target = 'en';
    for (const raw of langs) {
      const lang = String(raw || '').toLowerCase();
      if (lang.startsWith('zh')) {
        target = 'zh';
        break;
      }
      if (lang.startsWith('en')) {
        target = 'en';
        break;
      }
    }
  }

  if (target === 'zh') {
    window.location.replace(normalizedBase + 'zh/' + window.location.search + window.location.hash);
  }
})();`

export default defineConfig({
  title: 'Rummo',
  base,
  head: [['script', {}, localeRedirectScript]],
  locales: {
    root: {
      label: 'English',
      lang: 'en-US',
      description: 'Player guide for the Rummo plugin',
      themeConfig: {
        nav: [
          { text: 'Getting Started', link: '/guide/getting-started' },
          { text: 'Skills', link: '/skills/mining' },
          { text: 'Commands', link: '/guide/commands' },
        ],
        sidebar: [
          {
            text: 'Guide',
            items: [
              { text: 'Getting Started', link: '/guide/getting-started' },
              { text: 'Active Abilities', link: '/guide/abilities' },
              { text: 'Commands', link: '/guide/commands' },
            ],
          },
          {
            text: 'Skills',
            items: [
              { text: 'Mining', link: '/skills/mining' },
              { text: 'Woodcutting', link: '/skills/woodcutting' },
              { text: 'Herbalism', link: '/skills/herbalism' },
              { text: 'Excavation', link: '/skills/excavation' },
              { text: 'Axes', link: '/skills/axes' },
              { text: 'Swords', link: '/skills/swords' },
              { text: 'Maces', link: '/skills/maces' },
              { text: 'Spears', link: '/skills/spears' },
              { text: 'Archery', link: '/skills/archery' },
              { text: 'Crossbows', link: '/skills/crossbows' },
              { text: 'Tridents', link: '/skills/tridents' },
              { text: 'Unarmed', link: '/skills/unarmed' },
              { text: 'Acrobatics', link: '/skills/acrobatics' },
              { text: 'Forging', link: '/skills/forging' },
              { text: 'Alchemy', link: '/skills/alchemy' },
              { text: 'Taming', link: '/skills/taming' },
              { text: 'Salvage', link: '/skills/salvage' },
              { text: 'Smelting', link: '/skills/smelting' },
            ],
          },
        ],
      },
    },
    zh: {
      label: '简体中文',
      lang: 'zh-CN',
      description: 'Rummo 插件玩家指南',
      themeConfig: {
        nav: [
          { text: '新手入门', link: '/zh/guide/getting-started' },
          { text: '技能', link: '/zh/skills/mining' },
          { text: '指令', link: '/zh/guide/commands' },
        ],
        sidebar: [
          {
            text: '指南',
            items: [
              { text: '新手入门', link: '/zh/guide/getting-started' },
              { text: '主动技能', link: '/zh/guide/abilities' },
              { text: '指令', link: '/zh/guide/commands' },
            ],
          },
          {
            text: '技能',
            items: [
              { text: '挖矿', link: '/zh/skills/mining' },
              { text: '挖矿经验表', link: '/zh/skills/mining-experience' },
              { text: '伐木', link: '/zh/skills/woodcutting' },
              { text: '草药学', link: '/zh/skills/herbalism' },
              { text: '挖掘', link: '/zh/skills/excavation' },
              { text: '斧技', link: '/zh/skills/axes' },
              { text: '剑术', link: '/zh/skills/swords' },
              { text: '重锤', link: '/zh/skills/maces' },
              { text: '长矛', link: '/zh/skills/spears' },
              { text: '箭术', link: '/zh/skills/archery' },
              { text: '弩术', link: '/zh/skills/crossbows' },
              { text: '三叉戟', link: '/zh/skills/tridents' },
              { text: '空手', link: '/zh/skills/unarmed' },
              { text: '杂技', link: '/zh/skills/acrobatics' },
              { text: '锻造', link: '/zh/skills/forging' },
              { text: '炼金', link: '/zh/skills/alchemy' },
              { text: '驯兽', link: '/zh/skills/taming' },
              { text: '拆解', link: '/zh/skills/salvage' },
              { text: '冶炼', link: '/zh/skills/smelting' },
            ],
          },
        ],
        outline: { label: '本页内容' },
        docFooter: { prev: '上一页', next: '下一页' },
        returnToTopLabel: '回到顶部',
        sidebarMenuLabel: '目录',
        darkModeSwitchLabel: '外观',
        langMenuLabel: '切换语言',
      },
    },
  },
  themeConfig: {
    search: {
      provider: 'local',
      options: {
        locales: {
          zh: {
            translations: {
              button: { buttonText: '搜索', buttonAriaLabel: '搜索' },
              modal: {
                noResultsText: '没有找到结果',
                resetButtonTitle: '清除搜索',
                footer: { selectText: '选择', navigateText: '切换', closeText: '关闭' },
              },
            },
          },
        },
      },
    },
  },
})
