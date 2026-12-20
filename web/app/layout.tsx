import type { Metadata, Viewport } from "next";
import { I18nProvider } from "@/lib/i18n";
import { THEME_BOOT } from "@/lib/ui";
import "./globals.css";
import "./apps.css";
import "./billing.css";

export const metadata: Metadata = {
  title: "Phoenix Connect",
  description: "A community chat platform where almost everything is free.",
};

export const viewport: Viewport = {
  themeColor: "#121214",
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" dir="ltr" data-theme="dark" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: THEME_BOOT }} />
      </head>
      <body>
        <I18nProvider>{children}</I18nProvider>
      </body>
    </html>
  );
}
