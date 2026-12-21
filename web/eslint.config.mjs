// ESLint 9 flat config for the httpProxy admin web app.
//
// - `eslint-config-next/core-web-vitals`: Next.js recommended rules + Core Web Vitals + React Hooks.
// - `eslint-config-next/typescript`: typescript-eslint recommended rules.
// - `npm run lint` runs `eslint . --max-warnings=0`, so any warning fails the quality gate.
// - Generated/build artifacts are ignored; `next-env.d.ts` is maintained by Next.js.
import { defineConfig, globalIgnores } from "eslint/config";
import nextVitals from "eslint-config-next/core-web-vitals";
import nextTypeScript from "eslint-config-next/typescript";

export default defineConfig([
  ...nextVitals,
  ...nextTypeScript,
  globalIgnores([".next/**", "out/**", "node_modules/**", "next-env.d.ts"]),
]);