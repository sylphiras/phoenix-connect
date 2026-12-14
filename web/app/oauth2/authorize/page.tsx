import { Suspense } from "react";
import type { Metadata } from "next";
import { AuthorizeApp } from "@/components/developers/Authorize";
import "../../developers/developers.css";

export const metadata: Metadata = { title: "Add an app · Phoenix Connect" };

export default function AuthorizePage() {
  return (
    <Suspense>
      <AuthorizeApp />
    </Suspense>
  );
}
