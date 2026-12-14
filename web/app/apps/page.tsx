import type { Metadata } from "next";
import { Suspense } from "react";
import { AppDirectory } from "@/components/AppDirectory";
import "../developers/developers.css";

export const metadata: Metadata = { title: "App Directory · Phoenix Connect" };

export default function AppsPage() {
  return (
    <Suspense>
      <AppDirectory />
    </Suspense>
  );
}
