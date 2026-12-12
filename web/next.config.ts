import type { NextConfig } from "next";

// In production Caddy sends /api and /gateway to the Rust server and everything else here.
// The rewrite makes `next dev` and `next start` work without Caddy too.
const apiOrigin = process.env.PHOENIX_API_ORIGIN ?? "http://127.0.0.1:8080";

const config: NextConfig = {
  output: "standalone",
  poweredByHeader: false,
  reactStrictMode: true,
  async rewrites() {
    return [{ source: "/api/v1/:path*", destination: `${apiOrigin}/api/v1/:path*` }];
  },
};

export default config;
