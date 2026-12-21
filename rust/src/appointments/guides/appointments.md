# Appointments

Manage appointments tenants and bookings from the terminal.

## Concepts

An appointments tenant is the workspace you configure schedules, services,
resources, and bookings under. Most commands need a tenant id. Select one once
with `tenant use`, or pass `--tenant-id` on each command. You can also set
`GDDY_APPOINTMENTS_TENANT_ID` (or `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`).

Bookings always start as a reservation. Automatic services confirm from
`RESERVED` to `CONFIRMED`. Manual services go `RESERVED` → `PENDING_APPROVAL` →
`CONFIRMED` (or `DECLINED`).

Writes send an `Idempotency-Key` automatically. Pass `--idempotency-key` when
you retry the same request. Updates and deletes that require concurrency control
need `--if-match` with the entity's current `etag` value, including the quotes.

## Select a tenant

1. List the tenants you can access:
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

## Reserve and confirm a booking

1. Find open slots (request body in a JSON file):
   ```bash
   gddy appointments booking slots --input slots.json
   ```
2. Reserve capacity:
   ```bash
   gddy appointments booking reserve --input reserve.json
   ```
3. Confirm an automatic reservation, or submit then approve a manual one:
   ```bash
   gddy appointments booking confirm --booking-id <booking-id>
   gddy appointments booking submit --booking-id <booking-id>
   gddy appointments booking approve --booking-id <booking-id> --if-match '"7"'
   ```

## Related

- `gddy appointments tenant --help`
- `gddy appointments booking --help`
- `gddy flags info appointments`
