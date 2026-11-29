import { defineConfig } from 'vitepress'

export default defineConfig({
  lang: 'zh-CN',
  title: 'Rummo',
  description: 'Rummo Wiki',
  // GitHub Pages serves project sites from a sub-path; CI passes it in.
  base: `${process.env.BASE_PATH ?? ''}/`,
})
