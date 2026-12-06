package com.koro.kororythm.sync

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import com.koro.kororythm.R
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.launch

/**
 * Syncs with a paired PC in the background (kept alive with a notification). Started from the
 * Sync screen with a PC, or by the auto-sync schedule, which looks for any paired PC nearby.
 */
class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {

    override suspend fun doWork(): Result {
        val store = SyncStore(applicationContext)
        val fp = inputData.getString(K_PC)
        val rec = com.koro.kororythm.debug.Recorder
        rec.log("WORK", "sync worker started (${if (fp == null) "auto-sync" else "asked from the Sync screen"}), attempt $runAttemptCount")
        val pcs = store.pcs()
        // Look again first: the PC may be reachable over a faster link now (USB tethering or the
        // USB cable beat Wi-Fi), or at a new address.
        val near = runCatching { SyncClient.discover() }.getOrDefault(emptyList())
        rec.log("WORK", "PCs answering: " + near.joinToString { "${it.name} @ ${it.host} over ${it.link.label}" }.ifEmpty { "none" })
        val best = { p: PairedPc -> near.firstOrNull { it.fp == p.fp } }
        var link: Link? = null
        val pc = (if (fp != null) pcs.firstOrNull { it.fp == fp } else pcs.firstOrNull { best(it) != null })
            ?.let { p -> best(p)?.let { h -> link = h.link; p.copy(host = h.host, port = h.port) } ?: p }
            ?: return Result.success()
        if (fp == null && link == null) return Result.success() // auto-sync: the PC isn't around
        rec.log("WORK", "syncing with ${pc.name} at ${pc.host}:${pc.port} over ${link?.label ?: "its saved address"}")
        runCatching { setForeground(foreground(pc.name, 0)) }
            .onSuccess { rec.log("WORK", "running as a foreground service (keeps going with the screen off)") }
            .onFailure { rec.error("WORK", "COULDN'T become a foreground service — Android may stop the sync after 10 minutes or when the screen locks", it) }
        val failed = kotlinx.coroutines.coroutineScope {
            val job = launch {
                var last = -1
                SyncBus.ui.collect { u ->
                    val pct = if (u.totalBytes > 0) (u.bytes * 100 / u.totalBytes).toInt() else 0
                    if (pct / 5 != last / 5) { last = pct; runCatching { setForegroundAsync(foreground(pc.name, pct)) } }
                }
            }
            try {
                SyncEngine(applicationContext, store).run(pc, link ?: Link.of(pc.host))
                false
            } catch (e: Exception) {
                rec.log("WORK", "sync ended with ${e.javaClass.simpleName}: ${e.message}" + if (isStopped && android.os.Build.VERSION.SDK_INT >= 31) " (worker stopped, reason $stopReason)" else if (isStopped) " (worker stopped)" else "")
                true
            } finally {
                job.cancel()
            }
        }
        rec.log("WORK", if (failed) "worker ends: failed" else "worker ends: done")
        return when {
            !failed -> Result.success()
            fp == null && runAttemptCount < 2 -> Result.retry()
            else -> Result.failure()
        }
    }

    override suspend fun getForegroundInfo(): ForegroundInfo = foreground("PC", 0)

    private fun foreground(pc: String, pct: Int): ForegroundInfo {
        val nm = applicationContext.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) nm.createNotificationChannel(NotificationChannel(CHANNEL, "Sync with PC", NotificationManager.IMPORTANCE_LOW))
        val n = NotificationCompat.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle("Syncing with $pc")
            .setContentText(SyncBus.ui.value.current ?: SyncBus.ui.value.message)
            .setProgress(100, pct, pct == 0)
            .setOngoing(true)
            .setSilent(true)
            .build()
        return if (Build.VERSION.SDK_INT >= 29) ForegroundInfo(NID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC) else ForegroundInfo(NID, n)
    }

    companion object {
        private const val K_PC = "pc"
        private const val CHANNEL = "sync"
        private const val NID = 4711
        const val NAME = "sync-now"
        private const val AUTO = "sync-auto"

        fun start(context: Context, pc: PairedPc) {
            WorkManager.getInstance(context).enqueueUniqueWork(
                NAME, ExistingWorkPolicy.KEEP,
                OneTimeWorkRequestBuilder<SyncWorker>().setInputData(workDataOf(K_PC to pc.fp)).build(),
            )
        }

        /** Every few hours, on Wi-Fi (unmetered) while charging. */
        fun schedule(context: Context, on: Boolean) {
            val wm = WorkManager.getInstance(context)
            if (!on) { wm.cancelUniqueWork(AUTO); return }
            val c = Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).setRequiresCharging(true).build()
            wm.enqueueUniquePeriodicWork(AUTO, ExistingPeriodicWorkPolicy.UPDATE, PeriodicWorkRequestBuilder<SyncWorker>(3, TimeUnit.HOURS).setConstraints(c).build())
        }
    }
}
