import { defineConfig } from 'vitepress'

export default defineConfig({
  lang: 'zh-CN',
  title: 'Rummo',
  description: 'Rummo 插件玩家指南',
  // GitHub Pages serves project sites from a sub-path; CI passes it in.
  base: `${process.env.BASE_PATH ?? ''}/`,
  themeConfig: {
    nav: [
      { text: '新手入门', link: '/guide/getting-started' },
      { text: '技能', link: '/skills/mining' },
      { text: '指令', link: '/guide/commands' },
    ],
    sidebar: [
      {
        text: '指南',
        items: [
          { text: '新手入门', link: '/guide/getting-started' },
          { text: '主动技能', link: '/guide/abilities' },
          { text: '指令', link: '/guide/commands' },
        ],
      },
      {
        text: '技能',
        items: [
          { text: '挖矿', link: '/skills/mining' },
          { text: '挖矿经验表', link: '/skills/mining-experience' },
          { text: '伐木', link: '/skills/woodcutting' },
          { text: '斧技', link: '/skills/axes' },
          { text: '空手', link: '/skills/unarmed' },
          { text: '剑术', link: '/skills/swords' },
          { text: '杂技', link: '/skills/acrobatics' },
          { text: '锻造', link: '/skills/forging' },
        ],
      },
    ],
    search: {
      provider: 'local',
      options: {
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
    outline: { label: '本页内容' },
    docFooter: { prev: '上一页', next: '下一页' },
    returnToTopLabel: '回到顶部',
    sidebarMenuLabel: '目录',
    darkModeSwitchLabel: '外观',
  },
})
