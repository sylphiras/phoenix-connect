import type { Metadata } from "next";
import { DirectoryAppPage } from "@/components/AppDirectory";
import "../../developers/developers.css";

export const metadata: Metadata = { title: "App Directory · Phoenix Connect" };

export default function AppPage() {
  return <DirectoryAppPage />;
}
