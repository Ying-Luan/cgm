// @ts-check
import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";
import tailwindcss from "@tailwindcss/vite";
import starlightLandingFooter from "starlight-landing-footer";

// https://astro.build/config
export default defineConfig({
  site: "https://cgm.yingluan.cc/",
  integrations: [
    starlight({
      title: "CGM",
      // logo: {},
      social: [
        {
          icon: "github",
          label: "GitHub",
          href: "https://github.com/Ying-Luan/cgm",
        },
      ],
      sidebar: [
        {
          label: "Command Reference",
          translations: {
            "zh-CN": "命令参考",
          },
          slug: "usage",
        },
      ],
      customCss: ["./src/styles/global.css"],
      locales: {
        root: {
          label: "English",
          lang: "en",
        },
        "zh-cn": {
          label: "简体中文",
          lang: "zh-CN",
        },
      },
      plugins: [starlightLandingFooter()],
      lastUpdated: true,
      editLink: {
        baseUrl: "https://github.com/Ying-Luan/cgm/edit/master/website/",
      },
    }),
  ],
  vite: {
    plugins: [tailwindcss()],
  },
});
