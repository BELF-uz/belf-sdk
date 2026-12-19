export function createCalendarApi(hostApi) {
  return Object.freeze({
    request(path, options = {}) {
      return hostApi.request(`/api/modules/calendar${path}`, options);
    },
  });
}
