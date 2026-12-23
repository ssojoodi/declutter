#include "Bridge.h"
#include <libproc.h>
#include <sys/resource.h>
#include <stdlib.h>
#include <unistd.h>

void dc_processes(void *context, ProcessVisitor visit) {
    int capacity = proc_listallpids(NULL, 0) + 256;
    pid_t *ids = calloc(capacity, sizeof(pid_t));
    if (!ids) return;
    int count = proc_listallpids(ids, capacity * sizeof(pid_t));
    for (int i = 0; i < count && i < capacity; ++i) {
        pid_t pid = ids[i];
        if (pid <= 1 || pid == getpid()) continue;
        struct proc_bsdinfo info = {0};
        if (proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) != sizeof(info)) continue;
        uint64_t energy = 0;
#ifdef RUSAGE_INFO_V6
        struct rusage_info_v6 usage = {0};
        if (proc_pid_rusage(pid, RUSAGE_INFO_V6, (rusage_info_t *)&usage) == 0) {
            energy = usage.ri_energy_nj;
        } else
#else
        struct rusage_info_v4 usage = {0};
#endif
        if (proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&usage) != 0) continue;
        info.pbi_name[sizeof(info.pbi_name)-1] = 0;
        info.pbi_comm[sizeof(info.pbi_comm)-1] = 0;
        visit(context, pid, info.pbi_ppid, info.pbi_name[0] ? info.pbi_name : info.pbi_comm,
              usage.ri_proc_start_abstime, usage.ri_resident_size,
              usage.ri_user_time + usage.ri_system_time, energy);
    }
    free(ids);
}
