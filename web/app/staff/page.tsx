import type { Metadata } from "next";
import { StaffDashboard } from "@/components/staff/Dashboard";
import "./staff.css";

export const metadata: Metadata = {
  title: "Staff dashboard · Phoenix Connect",
  robots: { index: false, follow: false },
};

export default function StaffPage() {
  return <StaffDashboard />;
}
