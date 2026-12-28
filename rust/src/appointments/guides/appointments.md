---
summary: Manage appointment tenants, schedules, resources, services, and bookings with gddy
---

# Appointments

This guide shows how to choose a tenant, set up when customers can book, and reserve a booking with the `gddy` CLI.

## Concepts

The following terms and concepts are relevant to appointments:

**Tenant**: the account area that owns schedules, resources, services, and bookings. Commands take its ID as `--tenant-id`. List tenants with `tenant list`, select one with `tenant use`, pass `--tenant-id`, or set `GDDY_APPOINTMENTS_TENANT_ID` (or `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`).

**Schedule**: the repeating hours when customers can book. A tenant, a resource, or a service can own a schedule.

**Override**: a one-time change on a schedule that closes or opens a time range, for example a holiday.

**Resource**: a bookable person, room, or piece of equipment. A service names the resources it needs.

**Service**: what a customer books. You set how long it lasts and whether confirmation is automatic or manual.

**Booking**: a reserved time for a service. You confirm an automatic reservation directly. A manual service doesn't confirm until you submit it and then approve it.

## Select a tenant

Pick a tenant once so later commands can omit `--tenant-id`.

1. List the tenants you can access:
   ```bash
   gddy appointments tenant list
   ```
2. Select one for this environment:
   ```bash
   gddy appointments tenant use <tenant-id>
   ```
3. Show the tenant later commands will use:
   ```bash
   gddy appointments tenant current
   ```

## Set up a schedule

Create the repeating hours customers can book. The owner is the tenant you selected in "Select a tenant" earlier in this guide, unless you pass `--owner-id`.

1. Create weekday hours:
   ```bash
   gddy appointments schedule create --start-time 2027-01-04T15:00:00Z --duration PT8H --recurrence "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"
   ```

`--duration` is an [ISO 8601](https://en.wikipedia.org/wiki/ISO_8601#Durations) duration. `PT8H` is eight hours, and `PT30M` is 30 minutes.

`--recurrence` is an [RFC 5545](https://datatracker.ietf.org/doc/html/rfc5545#section-3.3.10) recurrence rule without the `RRULE:` prefix. `FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR` repeats every Monday through Friday. Supported keys include `FREQ` (`DAILY`, `WEEKLY`, `MONTHLY`, `YEARLY`), `INTERVAL`, `BYDAY`, `BYMONTHDAY`, `BYMONTH`, `WKST`, `COUNT`, and `UNTIL`.

For more than one rule, or an owner that's not the selected tenant, start from an example file.

1. Write a starter file:
   ```bash
   gddy appointments schedule example --file schedule.json
   ```
2. Set `owner.id` in that file to your tenant ID.
3. Create the schedule from the file:
   ```bash
   gddy appointments schedule create --input schedule.json
   ```

The tenant owns the weekly rule in this example:

```json
{
  "owner": {
    "type": "TENANT",
    "id": "<tenant-id>"
  },
  "recurrenceRules": [
    {
      "startTime": "2027-01-04T15:00:00Z",
      "duration": "PT8H",
      "recurrence": "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"
    }
  ]
}
```

## Set up a resource

Create the person, room, or equipment a service can book. Copy the resource ID from the result.

1. Create a staff resource:
   ```bash
   gddy appointments resource create --name "Alex Rivera" --type STAFF
   ```

`--capacity` defaults to 1. `--allocation-mode` is `EXCLUSIVE` or `SHARED`, and `SHARED` is the default. `--status` is `ACTIVE` or `INACTIVE`.

Pass `--input` with a JSON file when you need `contact`. The flags cover `--name`, `--type`, `--capacity`, `--allocation-mode`, and `--status` only. Run `gddy appointments resource example` for a starter. Don't pass `--input` together with the field flags.

## Set up a service

Create what customers book, and point it at a resource from "Set up a resource" earlier in this guide.

1. Create a 30-minute service:
   ```bash
   gddy appointments service create --name "30-minute consultation" --duration PT30M --resource-id <resource-id>
   ```

`--duration` uses the same ISO 8601 form as in "Set up a schedule" earlier in this guide. Repeat `--resource-id` when the service can use more than one resource. `--approval-mode` is `AUTOMATIC` (the default) or `MANUAL`. `--min-quantity` and `--capacity-units` default to 1. `--max-quantity` defaults to `--min-quantity` when you omit it.

Pass `--input` with a JSON file when you need more than one resource requirement. The flags cover one requirement built from `--resource-id`, `--min-quantity`, `--max-quantity`, and `--capacity-units`. Run `gddy appointments service example` for a starter. Don't pass `--input` together with the field flags.

## Add an override

Close or open one time range on a schedule, for example a holiday. An override doesn't change the repeating hours.

1. Close one day:
   ```bash
   gddy appointments schedule overrides create --schedule-id <schedule-id> --type UNAVAILABLE --start-time 2027-07-04T00:00:00Z --end-time 2027-07-05T00:00:00Z
   ```

Use `--type AVAILABLE` when you want hours outside the repeating schedule.

## Reserve a booking

Search a future window, copy a slot's `startTime`, and reserve that exact time. A manual service doesn't confirm until you submit it and then approve it. Customers can also book through GoDaddy products when your plan includes that.

1. Find open slots for the service in a future window:
   ```bash
   gddy appointments booking slots --service-id <service-id> --start-time 2027-01-12T15:00:00Z --end-time 2027-01-16T23:00:00Z
   ```
2. Reserve one slot with a returned item's `startTime`, and pass the page's `serviceRevision` when you want the reservation to fail if the service changed:
   ```bash
   gddy appointments booking reserve --service-id <service-id> --start-time <start-time> --participant-name "Jordan Lee" --expected-service-revision <service-revision>
   ```
3. (_Optional_) Confirm an automatic reservation:
   ```bash
   gddy appointments booking confirm --booking-id <booking-id>
   ```
4. (_Optional_) Submit a manual reservation:
   ```bash
   gddy appointments booking submit --booking-id <booking-id>
   ```
5. (_Optional_) Approve that pending booking:
   ```bash
   gddy appointments booking approve --booking-id <booking-id>
   ```

The `<service-id>` placeholder is the `id` from `gddy appointments service list`. The `<booking-id>` placeholder is the `id` from the reserve result. The `<start-time>` placeholder is a slot `startTime`, not a time you invent.

## Related

Run these commands when you want the full flag list.

- `gddy appointments tenant --help`: list, select, and update tenants
- `gddy appointments schedule --help`: schedules and overrides
- `gddy appointments resource --help`: people, rooms, and equipment
- `gddy appointments service --help`: what customers book
- `gddy appointments booking --help`: slots, reservations, and confirmations
