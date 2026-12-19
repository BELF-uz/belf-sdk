import { lazy } from "react";

const CalendarRoot = lazy(() =>
  import("./index.jsx").then((module) => ({ default: module.CalendarRoot })),
);

export const routes = [
  {
    id: "calendar",
    path: "/calendar",
    component: CalendarRoot,
  },
];
