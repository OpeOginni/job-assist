import { defineConfig } from "astro/config"
import tailwindcss from "@tailwindcss/vite"

export default defineConfig({
  site: "https://assist.opeoginni.dev",
  vite: { plugins: [tailwindcss()] },
})
