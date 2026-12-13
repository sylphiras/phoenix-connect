import type { Metadata } from "next";
import { DeveloperPortal } from "@/components/developers/Portal";
import "./developers.css";

export const metadata: Metadata = { title: "Developer portal · Phoenix Connect" };

export default function DevelopersPage() {
  return <DeveloperPortal />;
}
