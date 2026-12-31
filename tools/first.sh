#!/bin/sh
# Developer helper: fresh start, then a script that prepares the page, then how long the player needs for a first and a second song.
# usage: [AG_...] first.sh <label> <prepare script>
taskkill //F //IM afterglow.exe > /dev/null 2>&1; sleep 3; echo "##### $1"
./target/debug/afterglow.exe --mute --quiet --far > shots/f.log 2>&1 & sleep 12
tools/js.sh shots/f.log "$2"
T="const p=document.querySelector('#movie_player'); const t0=performance.now(); performance.clearResourceTimings(); p.loadVideoById('ID'); let ms=-1; for(let i=0;i<150;i++){await new Promise(r=>setTimeout(r,100)); if(p.getVideoData()?.video_id==='ID'&&document.querySelector('video').currentTime>0.3){ms=Math.round(performance.now()-t0);break}} const c={}; performance.getEntriesByType('resource').forEach(e=>{const k=e.name.split('?')[0].replace(/^https:..[a-z0-9.-]*googlevideo.com.*/,'media').split('/').slice(-2).join('/').slice(0,34);c[k]=c[k]||[0,0];c[k][0]++;c[k][1]=Math.max(c[k][1],Math.round(e.startTime+e.duration-t0))}); return {ms,c}"
tools/js.sh shots/f.log "$(echo "$T" | sed 's/ID/5NV6Rdv1a3I/g')"
tools/js.sh shots/f.log "$(echo "$T" | sed 's/ID/NF-kLy44Hls/g')"
