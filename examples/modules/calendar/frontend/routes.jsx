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


routes.push({
  id: "calendar.overview",
  path: "/calendar/overview",
  component: lazy(() =>
    import("./pages/calendar-overview.jsx").then((module) => ({ default: module.CalendarOverviewPage })),
  ),
});
