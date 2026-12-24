---
summary: Manage appointment schedules, resources, services, and bookings with gddy
---

# Appointments

This guide explains how to manage your appointments with the `gddy` CLI, including scheduling, resources, and bookings.

## Concepts

**Workspace**: your appointments account area. It owns schedules, resources, services, and bookings. Most commands need its ID (still passed as `--tenant-id`). List the ones you can access with `tenant list`, then select one with `tenant use`, pass `--tenant-id`, or set `GDDY_APPOINTMENTS_TENANT_ID` (or `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`).

**Schedule**: the recurring hours when customers can book appointments. Overrides temporarily open or close specific time ranges on that schedule.

**Resource**: a bookable person, room, or asset. Services declare which resources they need.

**Service**: what customers book.

**Booking**: a time interval reserved by a customer for a service. Confirmation is automatic or manual, depending on the service's confirmation settings.

## Select a workspace

Pick a workspace once so later commands can omit `--tenant-id`.

1. List the workspaces you can access:
   ```bash
   gddy appointments tenant list
   ```
2. Select one for this environment:
   ```bash
   gddy appointments tenant use <tenant-id>
   ```
3. Confirm the selection:
   ```bash
   gddy appointments tenant current
   ```

## Set up schedules and services

Create the hours you're available, the people or rooms customers can book, and the services you offer. Start from an example file, edit the placeholders, then create.

1. Write a starter schedule file, replace the owner ID with your workspace ID, then create the schedule:
   ```bash
   gddy appointments schedule example --file schedule.json
   gddy appointments schedule create --input schedule.json
   ```
2. Write a starter resource file, edit the name and type, then create the resource:
   ```bash
   gddy appointments resource example --file resource.json
   gddy appointments resource create --input resource.json
   ```
3. Write a starter service file, put your resource ID in `resourceRequirements`, then create the service:
   ```bash
   gddy appointments service example --file service.json
   gddy appointments service create --input service.json
   ```
4. (_Optional_) Add an override for a holiday or special hours:
   ```bash
   gddy appointments schedule overrides example --file override.json
   gddy appointments schedule overrides create --schedule-id <schedule-id> --input override.json
   ```

A schedule example looks like this (weekday availability owned by the workspace):

```json
{
  "owner": {
    "type": "TENANT",
    "id": "<tenant-id>"
  },
  "recurrenceRules": [
    {
      "startTime": "2026-01-05T15:00:00Z",
      "duration": "PT8H",
      "recurrence": "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"
    }
  ]
}
```

Use `--request-schema` on any `example` command when you want the full field list instead of a filled starter.

## Reserve and confirm a booking

Use these commands when you want to reserve or manage a booking yourself. Customers may also book through GoDaddy products when that's available for your plan.

1. Find open time slots:
   ```bash
   gddy appointments booking example --for slots --file slots.json
   gddy appointments booking slots --input slots.json
   ```
2. Reserve a slot:
   ```bash
   gddy appointments booking example --for reserve --file reserve.json
   gddy appointments booking reserve --input reserve.json
   ```
3. For a service that confirms automatically, confirm the reservation:
   ```bash
   gddy appointments booking confirm --booking-id <booking-id>
   ```
4. For a service that needs approval, submit it, then approve it:
   ```bash
   gddy appointments booking submit --booking-id <booking-id>
   gddy appointments booking approve --booking-id <booking-id>
   ```

## Related

- `gddy appointments tenant --help`
- `gddy appointments schedule --help`
- `gddy appointments resource --help`
- `gddy appointments service --help`
- `gddy appointments booking --help`
